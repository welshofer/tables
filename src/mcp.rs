//! The Model Context Protocol server that local agents such as Claude Code start.
//!
//! `tables --canvas mcp` speaks MCP over standard input and output. It answers what the tools are
//! itself and passes each call to the running app over a socket, so the app is the only thing that
//! touches the tables. It opens the app when a call finds it closed. Canvas and the single-table
//! editor, which `tables mcp` serves, each have a [`Service`] of their own.

use std::fs::Permissions;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rune::{AppHandle, Tx};
use serde_json::{Value, json};

/// The version without a handshake: each request names the version it uses.
const MODERN: &str = "2026-07-28";
/// Versions that open with `initialize`, newest first.
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Has the app open without taking focus from the window in use.
pub const BEHIND: &str = "--behind";

/// How long the window has to answer. A dialog holds it up.
const ANSWER: Duration = Duration::from_secs(30);
const LAUNCH: Duration = Duration::from_secs(15);

/// How a tool is described to agents.
pub fn tool(name: &str, about: &str, reads: bool, required: &[&str], properties: Value) -> Value {
    json!({
        "name": name,
        "description": about,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        },
        "annotations": {"readOnlyHint": reads, "openWorldHint": false},
    })
}

/// What one of the apps offers to agents.
pub struct Service {
    /// What it is called in an agent's list of servers.
    pub name: &'static str,
    pub title: &'static str,
    pub instructions: fn() -> String,
    pub tools: fn() -> Vec<Value>,
    /// Beside what the app saves, where only this person can reach it.
    pub socket: fn() -> Option<PathBuf>,
    /// The arguments that open the app behind the window in use.
    pub open: &'static [&'static str],
    /// Whether it can run while the other app of the same bundle does.
    pub beside: bool,
    /// Whether it asks who is calling.
    pub credits: bool,
}

/// Runs one tool and says who asked for it, if that is known.
pub type Call<S> = fn(&mut S, &str, Value, Option<&str>, &mut Tx) -> Result<Value, String>;

/// Takes agents' calls while the app runs. Without a socket the app works as usual.
pub fn listen<S: 'static>(service: &'static Service, call: Call<S>, app: AppHandle<S>) {
    std::thread::spawn(move || {
        if let Err(e) = accept(service, call, &app) {
            eprintln!("{} can’t take calls from agents: {e}", service.title);
        }
    });
}

fn accept<S: 'static>(service: &Service, call: Call<S>, app: &AppHandle<S>) -> io::Result<()> {
    let path = (service.socket)().ok_or(io::ErrorKind::NotFound)?;
    if UnixStream::connect(&path).is_ok() {
        return Err(io::ErrorKind::AddrInUse.into());
    }
    // One left by a run that has ended.
    std::fs::remove_file(&path).ok();
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, Permissions::from_mode(0o600))?;
    for stream in listener.incoming().flatten() {
        // An agent that hangs up early has nothing left to be told.
        answer(service, call, app, stream).ok();
    }
    Ok(())
}

/// One connection carries one call: a line in, a line out.
fn answer<S: 'static>(
    service: &Service,
    call: Call<S>,
    app: &AppHandle<S>,
    mut stream: UnixStream,
) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    let (name, args, client) = request(&line)?;
    let (send, reply) = mpsc::channel();
    app.update(move |app, tx| {
        send.send(call(app, &name, args, client.as_deref(), tx))
            .ok();
    });
    let busy = format!("{} is busy, perhaps with a dialog open.", service.title);
    let reply = reply.recv_timeout(ANSWER).unwrap_or(Err(busy));
    writeln!(stream, "{}", json!(reply))
}

/// The tool, its arguments and, from those who say, who is calling.
fn request(line: &str) -> serde_json::Result<(String, Value, Option<String>)> {
    serde_json::from_str(line)
        .or_else(|_| serde_json::from_str(line).map(|(name, args)| (name, args, None)))
}

/// Reads requests until the agent closes standard input.
pub fn serve(service: &Service) {
    let mut out = io::stdout().lock();
    let mut client = None;
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(request) => respond(service, &request, &mut client),
            Err(e) => Some(failure(Value::Null, -32700, &e.to_string())),
        };
        if let Some(reply) = reply
            && writeln!(out, "{reply}").and_then(|()| out.flush()).is_err()
        {
            return;
        }
    }
}

fn failure(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// The reply to one message, or `None` for a notification. Remembers what the agent is called.
pub fn respond(service: &Service, request: &Value, client: &mut Option<String>) -> Option<Value> {
    let id = request.get("id")?.clone();
    let params = &request["params"];
    let asked = params["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str();
    if let Some(asked) = asked.filter(|v| *v != MODERN) {
        let mut reply = failure(id, -32022, "Unsupported protocol version");
        reply["error"]["data"] = json!({"supported": [MODERN], "requested": asked});
        return Some(reply);
    }
    let info = json!({
        "name": service.name,
        "title": service.title,
        "version": env!("CARGO_PKG_VERSION")
    });
    let known = &params["_meta"]["io.modelcontextprotocol/clientInfo"];
    let about = [known, &params["clientInfo"]].into_iter();
    let named = about.flat_map(|info| [&info["title"], &info["name"]]);
    if let Some(name) = named.filter_map(Value::as_str).find(|name| !name.is_empty()) {
        *client = Some(name.to_owned());
    }
    let mut result = match request["method"].as_str().unwrap_or_default() {
        "server/discover" => json!({
            "supportedVersions": [MODERN],
            "capabilities": {"tools": {}},
            "instructions": (service.instructions)(),
            "ttlMs": 300_000,
            "cacheScope": "public",
        }),
        "initialize" => {
            let version = LEGACY
                .into_iter()
                .find(|v| params["protocolVersion"] == *v)
                .unwrap_or(LEGACY[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": info,
                "instructions": (service.instructions)(),
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({
            "tools": (service.tools)(),
            "ttlMs": 300_000,
            "cacheScope": "public",
        }),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            if !(service.tools)().iter().any(|t| t["name"] == name) {
                return Some(failure(id, -32602, &format!("Unknown tool: {name}")));
            }
            let args = match &params["arguments"] {
                Value::Null => json!({}),
                args => args.clone(),
            };
            let (text, failed) = match forward(service, name, &args, client.as_deref()) {
                Ok(v) => (v.to_string(), false),
                Err(e) => (e, true),
            };
            json!({"content": [{"type": "text", "text": text}], "isError": failed})
        }
        method => return Some(failure(id, -32601, &format!("Unknown method: {method}"))),
    };
    if asked.is_some() {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": info});
    }
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// Has the app run a tool.
pub fn forward(
    service: &Service,
    name: &str,
    args: &Value,
    client: Option<&str>,
) -> Result<Value, String> {
    let lost = |e: io::Error| format!("Couldn’t reach {}: {e}", service.title);
    let path = (service.socket)().ok_or("There is no folder to keep tables in.")?;
    let mut stream = match UnixStream::connect(&path) {
        Ok(stream) => stream,
        Err(_) => launch(service, &path).map_err(lost)?,
    };
    stream
        .set_read_timeout(Some(ANSWER + Duration::from_secs(5)))
        .map_err(lost)?;
    // An editor that doesn't ask who is calling may be from before anyone said.
    let request = match service.credits {
        true => json!([name, args, client]),
        false => json!([name, args]),
    };
    writeln!(stream, "{request}").map_err(lost)?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).map_err(lost)?;
    serde_json::from_str::<Result<Value, String>>(&line)
        .unwrap_or_else(|_| Err(format!("{} closed before it answered.", service.title)))
}

/// Opens the app behind the window in use, and waits until it takes calls.
fn launch(service: &Service, socket: &Path) -> io::Result<UnixStream> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let mut command = match crate::app_bundle(&exe) {
        Some(bundle) => {
            let mut open = Command::new("open");
            // The window of the other app doesn't serve this socket.
            if service.beside {
                open.arg("-n");
            }
            open.arg("-g").arg(bundle).arg("--args").args(service.open);
            open
        }
        None => {
            let mut app = Command::new(&exe);
            app.args(service.open);
            app
        }
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Outlives the agent that needed it.
        .process_group(0)
        .spawn()?;
    let start = Instant::now();
    loop {
        match UnixStream::connect(socket) {
            Ok(stream) => return Ok(stream),
            Err(e) if start.elapsed() > LAUNCH => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_reaches_the_app_is_a_request_from_this_version_or_the_last() {
        let last = request(r#"["read", {"table": 1}]"#).unwrap();
        assert_eq!(last, ("read".into(), json!({"table": 1}), None));
        let this = request(r#"["read", {}, "Claude"]"#).unwrap();
        assert_eq!(this, ("read".into(), json!({}), Some("Claude".into())));
        assert_eq!(request(r#"["read", {}, null]"#).unwrap().2, None);
        for odd in ["[]", r#"["read"]"#, "{}", "7", "", r#"[1, {}]"#] {
            assert!(request(odd).is_err(), "{odd}");
        }
    }
}
