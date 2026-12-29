//! Talks to the services, and keeps the keys in Keychain. Nothing goes through a server of ours.

use super::provider::{Answer, Provider, Question};
use security_framework::passwords::{
    PasswordOptions, delete_generic_password, generic_password, set_generic_password,
};
use security_framework_sys::base::errSecItemNotFound;
use serde_json::Value as Json;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use zeroize::Zeroizing;

const SERVICE: &str = "app.tables.assistant";
const KEYCHAIN: &str =
    "Keychain didn’t give Tables access to the key. Unlock your login keychain and try again.";
pub(super) const STOPPED: &str = "Stopped.";
/// How long a research may take, from the first search to the finished table.
const RESEARCH: Duration = Duration::from_secs(15 * 60);

pub(super) type Key = Zeroizing<String>;

pub(super) fn key(p: Provider) -> Result<Option<Key>, String> {
    match generic_password(PasswordOptions::new_generic_password(SERVICE, p.id())) {
        Ok(data) => String::from_utf8(data)
            .map(|key| Some(Zeroizing::new(key)))
            .map_err(|_| KEYCHAIN.into()),
        Err(e) if e.code() == errSecItemNotFound => Ok(None),
        Err(_) => Err(KEYCHAIN.into()),
    }
}

pub(super) fn keep(p: Provider, key: &str) -> Result<(), String> {
    set_generic_password(SERVICE, p.id(), key.as_bytes()).map_err(|_| KEYCHAIN.into())
}

pub(super) fn forget(p: Provider) -> Result<(), String> {
    match delete_generic_password(SERVICE, p.id()) {
        Err(e) if e.code() != errSecItemNotFound => Err(KEYCHAIN.into()),
        _ => Ok(()),
    }
}

pub(super) fn http(redirects: u32) -> Agent {
    Agent::config_builder()
        .https_only(!cfg!(debug_assertions))
        .max_redirects(redirects)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(600)))
        // The Mac encrypts. An app without encryption of its own has nothing to declare.
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent()
}

static HTTP: LazyLock<Agent> = LazyLock::new(|| http(0));

fn address(p: Provider, path: &str) -> String {
    // Tests with a stand-in on this computer. An app that people use only knows the real one.
    #[cfg(debug_assertions)]
    if let Ok(host) = std::env::var("TABLES_ASSISTANT_HOST") {
        return format!("{host}/{}{path}", p.id());
    }
    format!("{}{path}", p.host())
}

/// Why a request didn't work, and whether it could a moment later.
struct Refusal {
    why: String,
    passing: bool,
    wait: Option<Duration>,
}

fn send(p: Provider, key: &str, path: &str, body: Option<&Json>) -> Result<Json, Refusal> {
    let url = address(p, path);
    let company = p.company();
    let lost = || Refusal {
        why: format!("Couldn’t reach {company}. Check your internet connection and try again."),
        passing: true,
        wait: None,
    };
    let headers = p.headers(key);
    let response = match body {
        Some(body) => {
            let mut request = HTTP.post(&url).header("content-type", "application/json");
            for (name, value) in &headers {
                request = request.header(*name, value);
            }
            request.send(serde_json::to_vec(body).unwrap_or_default())
        }
        None => {
            let mut request = HTTP.get(&url);
            for (name, value) in &headers {
                request = request.header(*name, value);
            }
            request.call()
        }
    };
    let mut response = response.map_err(|_| lost())?;
    let status = response.status().as_u16();
    let wait = response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok()?.trim().parse().ok())
        .map(Duration::from_secs);
    let bytes = response
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| lost())?;
    let reply: Json = serde_json::from_slice(&bytes).unwrap_or_default();
    if (200..300).contains(&status) {
        return Ok(reply);
    }
    let (why, passing) = refused(p, status, &reply);
    Err(Refusal { why, passing, wait })
}

/// Says what someone can do about it. What isn't known here is said in the words of the service.
fn refused(p: Provider, status: u16, reply: &Json) -> (String, bool) {
    let company = p.company();
    let error = match reply {
        Json::Array(all) => &all.first().unwrap_or(&Json::Null)["error"],
        _ => &reply["error"],
    };
    let said = error["message"].as_str().unwrap_or_default();
    let has = |words: &[&str]| {
        let all = format!("{said} {} {}", error["code"], error["type"]).to_lowercase();
        words.iter().any(|word| all.contains(word))
    };
    if has(&[
        "insufficient_quota",
        "credit balance",
        "billing_error",
        "exceeded your current quota",
    ]) {
        let more = "Add some on its website, then try again.";
        return (
            format!("Your {company} account has no credit left. {more}"),
            false,
        );
    }
    if status == 401 || has(&["api key not valid", "invalid_api_key", "invalid x-api-key"]) {
        return (
            format!("{company} didn’t accept this key. Check it, or make a new one."),
            false,
        );
    }
    if has(&[
        "prompt is too long",
        "context_length_exceeded",
        "context window",
    ]) || status == 413
    {
        return (
            "This conversation has become too long. Start a new one.".into(),
            false,
        );
    }
    match status {
        404 if has(&["model"]) => (
            format!("This {company} key can’t use the model. Choose another one."),
            false,
        ),
        429 => (
            format!("{company} limits how much this key may ask right now. Try again in a minute."),
            true,
        ),
        500.. => (
            format!("{company} has a problem right now. Try again in a minute."),
            true,
        ),
        _ if said.is_empty() => (
            format!("{company} refused the request (error {status})."),
            false,
        ),
        _ => (format!("{company} refused the request: {said}"), false),
    }
}

/// Sleeps, unless someone stops the assistant meanwhile.
pub(super) fn pause(time: Duration, stop: &AtomicBool) -> Result<(), String> {
    let end = Instant::now() + time;
    while !stop.load(Ordering::Acquire) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(100)));
    }
    Err(STOPPED.into())
}

fn patiently(
    p: Provider,
    key: &str,
    path: &str,
    body: Option<&Json>,
    stop: &AtomicBool,
) -> Result<Json, String> {
    let mut waits = [2, 8].map(Duration::from_secs).into_iter();
    loop {
        if stop.load(Ordering::Acquire) {
            return Err(STOPPED.into());
        }
        let refusal = match send(p, key, path, body) {
            Ok(reply) => return Ok(reply),
            Err(refusal) => refusal,
        };
        let Some(wait) = waits.next().filter(|_| refusal.passing) else {
            return Err(refusal.why);
        };
        let wait = refusal.wait.unwrap_or(wait);
        if wait > Duration::from_secs(30) {
            return Err(refusal.why);
        }
        pause(wait, stop)?;
    }
}

/// Whether a key works. Some keys may not list models, but can still answer.
pub(super) fn try_key(p: Provider, key: &str) -> Result<(), String> {
    let known = key.chars().all(|c| c.is_ascii_graphic()) && !key.is_empty();
    if !known {
        return Err("A key has no spaces or special characters. Copy it again.".into());
    }
    match send(p, key, p.trial(), None) {
        Err(refusal) if !refusal.why.contains("scope") => Err(refusal.why),
        _ => Ok(()),
    }
}

pub(super) fn ask(
    p: Provider,
    key: &str,
    question: &Question,
    stop: &AtomicBool,
) -> Result<Answer, String> {
    let body = p.body(question);
    let mut reply = patiently(p, key, p.path(), Some(&body), stop)?;
    // Longer work goes on over there until it is done.
    let began = Instant::now();
    while matches!(reply["status"].as_str(), Some("queued" | "in_progress"))
        && let Some(id) = reply["id"].as_str()
    {
        let path = format!("{}/{id}", p.path());
        let late = began.elapsed() > RESEARCH;
        if late || pause(Duration::from_secs(3), stop).is_err() {
            _ = send(
                p,
                key,
                &format!("{path}/cancel"),
                Some(&Json::Object(Default::default())),
            );
            return Err(match late {
                true => "The research took too long. Ask for less at once.".into(),
                false => STOPPED.into(),
            });
        }
        // What is included has to be asked for again.
        let include = "include[]=reasoning.encrypted_content&include[]=web_search_call.results";
        reply = patiently(p, key, &format!("{path}?{include}"), None, stop)?;
    }
    if reply["status"] == "failed"
        && let Some(why) = reply["error"]["message"].as_str()
    {
        return Err(format!("{} couldn’t finish: {why}", p.company()));
    }
    p.read(&reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn says_what_someone_can_do_about_a_refusal() {
        let why = |p, status, reply| refused(p, status, &reply);
        let quota = json!({"error": {"message": "You exceeded your current quota, please check your plan.",
            "type": "insufficient_quota", "code": "insufficient_quota"}});
        let (said, passing) = why(Provider::OpenAI, 429, quota);
        assert!(said.contains("no credit left") && !passing, "{said}");
        let low = json!({"type": "error", "error": {"type": "invalid_request_error",
            "message": "Your credit balance is too low to access the Anthropic API."}});
        assert!(
            why(Provider::Claude, 400, low)
                .0
                .starts_with("Your Anthropic account")
        );
        let wrong = json!([{"error": {"code": 400, "status": "INVALID_ARGUMENT",
            "message": "API key not valid. Please pass a valid API key."}}]);
        assert!(
            why(Provider::Gemini, 400, wrong)
                .0
                .contains("didn’t accept this key")
        );
        assert!(why(Provider::Claude, 529, json!({})).1);
        assert!(
            why(
                Provider::OpenAI,
                429,
                json!({"error": {"message": "Rate limit"}})
            )
            .1
        );
        let odd = json!({"error": {"message": "Unknown parameter: 'x'."}});
        assert_eq!(
            why(Provider::OpenAI, 400, odd),
            (
                "OpenAI refused the request: Unknown parameter: 'x'.".into(),
                false
            )
        );
    }

    #[test]
    fn a_key_with_a_space_or_line_break_never_leaves_the_mac() {
        for key in ["", "sk one", "sk-one\n", "sk-ünïque"] {
            assert!(
                try_key(Provider::OpenAI, key)
                    .unwrap_err()
                    .contains("Copy it again")
            );
        }
    }
}
