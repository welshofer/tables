// Rune's --tree is a development tool. Release binaries ignore it and open a real window.
#![cfg(all(target_os = "macos", feature = "personal", debug_assertions))]

use std::io::Write;
use std::process::{Command, Stdio};
use std::{env, fs};

use serde_json::Value;
use uuid::Uuid;

#[test]
fn default_launch_shows_canvas_and_sheets_while_classic_stays_available() {
    let root = env::temp_dir().join(format!("tables-launch-{}", Uuid::new_v4()));
    fs::create_dir(&root).unwrap();
    let window = |args: &[&str], file: &str| {
        let path = root.join(file);
        let output = Command::new(env!("CARGO_BIN_EXE_tables"))
            .env("RUNE_DIRS_ROOT", &root)
            .env_remove("RUNE_PREFS_DIR")
            .args(args)
            .arg("--tree")
            .arg(&path)
            .arg("--settle")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let tree: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        tree["elements"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|el| el["key"].as_str().map(str::to_owned))
            .collect::<std::collections::HashSet<_>>()
    };
    let default = window(&[], "default.json");
    let classic = window(&["--classic"], "classic.json");
    let agent = window(&["--behind"], "agent.json");
    // Agents connected before there were canvases still get the classic tables.
    let serves = |args: &[&str]| {
        let mut server = Command::new(env!("CARGO_BIN_EXE_tables"))
            .env("RUNE_DIRS_ROOT", &root)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let hello = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
        server.stdin.take().unwrap().write_all(hello).unwrap();
        let reply = server.wait_with_output().unwrap().stdout;
        let reply: Value = serde_json::from_slice(&reply).unwrap();
        reply["result"]["serverInfo"]["name"].clone()
    };
    assert_eq!(serves(&["--canvas", "mcp"]), "tables-canvas");
    assert_eq!(serves(&["mcp"]), "tables-local");
    fs::remove_dir_all(root).unwrap();
    for key in [
        "canvas",
        "table-0-title",
        "table-1-title",
        "inspector-toggle",
        "google-settings",
    ] {
        assert!(default.contains(key), "Default window missing {key}");
        assert!(
            !classic.contains(key),
            "Classic window unexpectedly contains {key}"
        );
    }
    assert!(classic.contains("workspace"));
    assert!(agent.contains("workspace"));
    assert!(!agent.contains("canvas"));
    assert!(!default.contains("workspace"));
}
