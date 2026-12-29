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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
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
pub(crate) const ANSWER: Duration = Duration::from_secs(30);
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

fn accept<S: 'static>(
    service: &'static Service,
    call: Call<S>,
    app: &AppHandle<S>,
) -> io::Result<()> {
    let path = (service.socket)().ok_or(io::ErrorKind::NotFound)?;
    if UnixStream::connect(&path).is_ok() {
        return Err(io::ErrorKind::AddrInUse.into());
    }
    // One left by a run that has ended.
    std::fs::remove_file(&path).ok();
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, Permissions::from_mode(0o600))?;
    for stream in listener.incoming().flatten() {
        let app = app.clone();
        // Each on its own, so that the time an agent waits isn't spent behind another one. One
        // that hangs up early has nothing left to be told.
        std::thread::spawn(move || answer(service, call, &app, stream).ok());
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
    let turn = Arc::new(AtomicBool::new(false));
    let begun = turn.clone();
    app.update(move |app, tx| {
        if take(&begun) {
            let reply = call(app, &name, args, client.as_deref(), tx);
            send.send(reply).ok();
        }
    });
    let reply = wait(&reply, &turn, ANSWER).unwrap_or_else(|begun| {
        Err(match begun {
            false => format!(
                "{} is busy, perhaps with a dialog open. Nothing was changed. Try again later.",
                service.title
            ),
            true => format!(
                "{} is still working on it. See what has changed before you try again.",
                service.title
            ),
        })
    });
    writeln!(stream, "{}", json!(reply))
}

/// Whether nobody has decided yet: the window begins with a call, or its agent gives up. An agent
/// tries again after that, and what it asked for must not happen twice.
pub(crate) fn take(turn: &AtomicBool) -> bool {
    !turn.swap(true, Ordering::AcqRel)
}

/// The answer to a call, or whether the call had begun when the time was up.
pub(crate) fn wait<T>(
    reply: &mpsc::Receiver<T>,
    turn: &AtomicBool,
    time: Duration,
) -> Result<T, bool> {
    match reply.recv_timeout(time) {
        Ok(reply) => Ok(reply),
        Err(_) if take(turn) => Err(false),
        Err(_) => reply.recv_timeout(time).map_err(|_| true),
    }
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
    if let Some(name) = named
        .filter_map(Value::as_str)
        .find(|name| !name.is_empty())
    {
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
            let Some(tool) = (service.tools)().into_iter().find(|t| t["name"] == name) else {
                return Some(failure(id, -32602, &format!("Unknown tool: {name}")));
            };
            let args = match &params["arguments"] {
                Value::Null => json!({}),
                args => args.clone(),
            };
            let reply = forward(service, name, &args, client.as_deref());
            tool_result(
                &tool,
                reply,
                service.name == "tables-canvas" && name == "show_canvas",
            )
        }
        method => return Some(failure(id, -32601, &format!("Unknown method: {method}"))),
    };
    if asked.is_some() {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": info});
    }
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// An image block and its metadata, without repeating the PNG in a text block.
pub(crate) fn image_result(reply: Result<Value, String>) -> Value {
    image_reply(reply, false)
}

fn image_reply(reply: Result<Value, String>, structured: bool) -> Value {
    match reply {
        Ok(mut image) => {
            let data = image
                .as_object_mut()
                .and_then(|v| v.remove("data"))
                .unwrap_or(Value::Null);
            let mut result = json!({"content":[{"type":"image","mimeType":"image/png","data":data},
                {"type":"text","text":image.to_string()}],"isError":false});
            if structured {
                result["structuredContent"] = image;
            }
            result
        }
        Err(error) => json!({"content":[{"type":"text","text":error}],"isError":true}),
    }
}

pub(crate) fn tool_result(tool: &Value, reply: Result<Value, String>, image: bool) -> Value {
    let structured = tool["outputSchema"].is_object();
    if image {
        return if structured {
            image_reply(reply, true)
        } else {
            image_result(reply)
        };
    }
    match reply {
        Ok(value) => {
            let mut result =
                json!({"content":[{"type":"text","text":value.to_string()}],"isError":false});
            if structured {
                result["structuredContent"] = value;
            }
            result
        }
        Err(error) => json!({"content":[{"type":"text","text":error}],"isError":true}),
    }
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
        .set_read_timeout(Some(ANSWER * 2 + Duration::from_secs(5)))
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
    fn a_call_that_was_given_up_never_begins() {
        let soon = Duration::from_millis(5);
        let (send, reply) = mpsc::channel();
        let turn = AtomicBool::new(false);
        assert_eq!(wait(&reply, &turn, soon), Err(false));
        assert!(!take(&turn), "The window finds it given up");
        // One that has begun is waited for some more, and its answer counts. A busy machine can
        // wake a thread much later than it asked for.
        let turn = AtomicBool::new(false);
        assert!(take(&turn));
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            send.send(7).unwrap();
        });
        assert_eq!(wait(&reply, &turn, Duration::from_secs(1)), Ok(7));
        late.join().unwrap();
        assert_eq!(wait(&reply, &turn, soon), Err(true));
    }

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
