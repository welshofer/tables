//! One short-lived desktop authorization attempt. The system browser gets
//! the PKCE challenge. Only Tables keeps the verifier for the token exchange.
use super::{MIME, SCOPE};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tables_macos_auth::{Error as AuthError, Session};

const LISTEN_ERROR: &str = "Tables couldn’t listen for the Google sign-in response.";
pub(super) const CANCELLED: &str = "Google sign-in was cancelled.";
const PRESENTATION_ERROR: &str =
    "macOS couldn’t start Google sign-in. Bring Tables to the front and try again.";
const TIMEOUT: &str = "Google sign-in timed out. Please try again.";
const INVALID: &str = "Google returned an invalid sign-in response. Please try again.";

pub(super) struct Grant {
    pub code: String,
    pub redirect_uri: String,
    pub verifier: String,
    pub file_id: Option<String>,
}

fn nonce() -> Result<String, &'static str> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Couldn’t prepare a secure Google sign-in.")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn authorization_url(
    client_id: &str,
    pick: bool,
    redirect_uri: &str,
    state: &str,
    verifier: &str,
) -> String {
    let mut url = form_urlencoded::Serializer::new(String::new());
    url.append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", SCOPE)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("state", state)
        .append_pair("code_challenge_method", "S256")
        .append_pair(
            "code_challenge",
            &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)),
        );
    if pick {
        url.append_pair("trigger_onepick", "true")
            .append_pair("mimetypes", MIME);
    }
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?{}",
        url.finish()
    )
}

pub(super) fn authorize(
    client_id: &str,
    pick: bool,
    cancel: &AtomicBool,
) -> Result<Grant, &'static str> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| LISTEN_ERROR)?;
    let host = listener.local_addr().map_err(|_| LISTEN_ERROR)?.to_string();
    let redirect_uri = format!("http://{host}");
    let state = nonce()?;
    let verifier = nonce()?;
    // Keep the user's email out of the authorization URL.
    let url = authorization_url(client_id, pick, &redirect_uri, &state, &verifier);
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED);
    }
    let session = Session::start(&url).map_err(|_| PRESENTATION_ERROR)?;
    let deadline = Instant::now() + Duration::from_secs(300);
    // Dropping the guard dismisses the system UI on every exit path, including
    // cancellation, a validated loopback callback, and timeout.
    let (code, file_id) = wait(listener, &host, &state, pick, cancel, deadline, || {
        session.check().map_err(|error| match error {
            AuthError::Cancelled => CANCELLED,
            AuthError::Unavailable => PRESENTATION_ERROR,
        })
    })?;
    Ok(Grant {
        code,
        redirect_uri,
        verifier,
        file_id,
    })
}

type Reply = Result<(String, Option<String>), &'static str>;

// Ignore unrelated requests (including browser preload and favicon traffic)
// until a callback carries the exact state of this attempt.
fn callback(request: &str, host: &str, state: &str, pick: bool) -> Option<Reply> {
    let mut lines = request.split("\r\n");
    let query = lines
        .next()?
        .strip_prefix("GET /?")?
        .strip_suffix(" HTTP/1.1")?;
    let mut hosts = lines.filter_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("host").then_some(value.trim())
    });
    if hosts.next()? != host || hosts.next().is_some() {
        return None;
    }
    let mut fields = HashMap::new();
    for (name, value) in form_urlencoded::parse(query.as_bytes()) {
        if fields.insert(name, value).is_some() {
            return None;
        }
    }
    if fields.get("state")? != state {
        return None;
    }
    if let Some(error) = fields.get("error") {
        return Some(Err(match error.as_ref() {
            "access_denied" => CANCELLED,
            "invalid_client" | "unauthorized_client" => "Check the Google desktop client settings.",
            _ => "Google couldn’t authorize Tables. Please try again.",
        }));
    }
    let Some(code) = fields.get("code") else {
        return Some(Err(INVALID));
    };
    if code.is_empty() || !code.bytes().all(|b| b.is_ascii_graphic()) {
        return Some(Err(INVALID));
    }
    let file_id = match (pick, fields.get("picked_file_ids")) {
        (false, None) => None,
        (true, Some(id)) if !id.is_empty() => {
            if !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Some(Err(INVALID));
            }
            Some(id.to_string())
        }
        (true, _) => return Some(Err("No spreadsheet selected.")),
        _ => return Some(Err(INVALID)),
    };
    Some(Ok((code.to_string(), file_id)))
}

fn wait(
    listener: TcpListener,
    host: &str,
    state: &str,
    pick: bool,
    cancel: &AtomicBool,
    deadline: Instant,
    session_status: impl Fn() -> Result<(), &'static str>,
) -> Reply {
    listener.set_nonblocking(true).map_err(|_| LISTEN_ERROR)?;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED);
        }
        session_status()?;
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(60));
                continue;
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err(LISTEN_ERROR),
        };
        let mut buf = [0; 16 * 1024];
        let request = headers(&mut stream, &mut buf, deadline, cancel);
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED);
        }
        let result = request.and_then(|s| callback(s, host, state, pick));
        let (status, body) = match &result {
            Some(Ok(_)) => ("200 OK", "Returning to Tables…"),
            Some(Err(_)) => (
                "200 OK",
                "Sign-in was not completed. Return to Tables to try again.",
            ),
            None => ("400 Bad Request", "Unrecognized request."),
        };
        // Never echo any part of the callback into the response.
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}"
        );
        if let Some(result) = result {
            return result;
        }
    }
    Err(TIMEOUT)
}

// Bound each connection separately so a stalled request cannot hold the
// listener until the end of the five-minute authorization window.
fn headers<'a>(
    stream: &mut TcpStream,
    buf: &'a mut [u8],
    deadline: Instant,
    cancel: &AtomicBool,
) -> Option<&'a str> {
    stream.set_nonblocking(true).ok()?;
    let end = deadline.min(Instant::now() + Duration::from_secs(2));
    let mut n: usize = 0;
    while Instant::now() < end && !cancel.load(Ordering::Relaxed) {
        match stream.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(count) => {
                let start = n.saturating_sub(3);
                n += count;
                if let Some(end) = buf[start..n].windows(4).position(|w| w == b"\r\n\r\n") {
                    return std::str::from_utf8(&buf[..start + end]).ok();
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorization_uses_pkce_and_only_the_picker_enables_file_selection() {
        // RFC 7636, Appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let redirect = "http://127.0.0.1:12345";
        let state = nonce().unwrap();
        assert_eq!(state.len(), 43);
        for pick in [false, true] {
            let url = authorization_url("id", pick, redirect, &state, verifier);
            assert!(!url.contains(verifier));
            let (base, query) = url.split_once('?').unwrap();
            assert_eq!(base, "https://accounts.google.com/o/oauth2/v2/auth");
            let fields: HashMap<_, _> = form_urlencoded::parse(query.as_bytes()).collect();
            assert_eq!(fields["scope"], SCOPE);
            assert_eq!(fields["redirect_uri"], redirect);
            assert_eq!(fields["state"], state);
            assert!(!fields.contains_key("login_hint"));
            assert_eq!(fields["prompt"], "consent");
            assert_eq!(fields["access_type"], "offline");
            assert_eq!(fields["code_challenge_method"], "S256");
            assert_eq!(
                fields["code_challenge"],
                "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
            );
            assert_eq!(
                fields.get("trigger_onepick").map(|s| s.as_ref()),
                pick.then_some("true")
            );
            assert_eq!(
                fields.get("mimetypes").map(|s| s.as_ref()),
                pick.then_some(MIME)
            );
        }
    }

    #[test]
    fn callbacks_reject_unrelated_requests_and_ambiguous_file_ids() {
        let parse = |query: &str, pick| {
            let request = format!("GET /?{query} HTTP/1.1\r\nHost: local\r\n\r\n");
            callback(&request, "local", "s", pick)
        };
        assert_eq!(
            parse("state=s&code=4%2Ftest", false),
            Some(Ok(("4/test".into(), None)))
        );
        assert_eq!(
            parse("state=s&error=access_denied", false),
            Some(Err(CANCELLED))
        );
        assert_eq!(parse("code=x", false), None);
        assert_eq!(parse("state=s&state=t&code=x", false), None);
        assert_eq!(parse("state=s&code=x&code=y", false), None);
        assert_eq!(parse("state=s&code=", false), Some(Err(INVALID)));
        assert_eq!(
            callback(
                "GET /?state=s&code=x HTTP/1.1\r\nHost: wrong\r\n\r\n",
                "local",
                "s",
                false
            ),
            None
        );
        for suffix in [
            "",
            "&picked_file_ids=",
            "&picked_file_ids=a%2Cb",
            "&picked_file_ids=..%2Fx",
        ] {
            assert!(
                parse(&format!("state=s&code=x{suffix}"), true)
                    .unwrap()
                    .is_err()
            );
        }
    }

    #[test]
    fn loopback_ignores_a_wrong_state_and_returns_the_valid_selection() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            wait(
                listener,
                &addr.to_string(),
                "right",
                true,
                &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(5),
                || Ok(()),
            )
        });
        for (state, status) in [("wrong", "400"), ("right", "200")] {
            let mut client = TcpStream::connect(addr).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            write!(client, "GET /?state={state}&code=4%2Ftest&picked_file_ids=abc_1-2 HTTP/1.1\r\nHost: {addr}\r\n\r\n").unwrap();
            let mut response = String::new();
            client.read_to_string(&mut response).unwrap();
            assert!(response.starts_with(&format!("HTTP/1.1 {status}")));
            assert!(!response.contains("test") && !response.contains("abc_1-2"));
        }
        assert_eq!(
            worker.join().unwrap().unwrap(),
            ("4/test".into(), Some("abc_1-2".into()))
        );
    }

    #[test]
    fn system_dismissal_finishes_without_waiting_for_a_redirect() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        assert_eq!(
            wait(
                listener,
                "",
                "",
                false,
                &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(2),
                || Err(CANCELLED)
            ),
            Err(CANCELLED)
        );
    }

    #[test]
    fn cancelled_or_expired_attempts_stop_without_a_browser_request() {
        for (cancelled, seconds, error) in [(true, 5, CANCELLED), (false, 0, TIMEOUT)] {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let deadline = Instant::now() + Duration::from_secs(seconds);
            assert_eq!(
                wait(
                    listener,
                    "",
                    "",
                    false,
                    &AtomicBool::new(cancelled),
                    deadline,
                    || Ok(())
                ),
                Err(error)
            );
        }
    }
}
