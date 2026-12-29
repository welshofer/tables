// How the app from the App Store runs scripts. The one built here ends them from inside.
#![cfg(target_os = "macos")]

use std::cell::Cell;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tables_macos_auth::script_process::run;

const SETUP: &str = "function ask(text) { return __tablesCall('ask', JSON.stringify(text)) }";

fn program() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_tables-script"))
}

fn result(source: &str) -> Result<Option<String>, (u32, String)> {
    let answer = |name: &str, json: &str| match json {
        "\"no\"" => Err("Not that.".into()),
        _ => Ok(format!("{name} {json} ✓")),
    };
    run(program(), SETUP, source, answer, || false, true)
}

#[test]
fn a_script_talks_to_the_app_and_says_what_it_comes_to() {
    let long = "é\n".repeat(200_000);
    assert_eq!(
        result("ask('Übung')"),
        Ok(Some(r#""ask \"Übung\" ✓""#.into()))
    );
    assert_eq!(
        result(&format!("ask(`{long}`).length > {}", long.len())),
        Ok(Some("true".into()))
    );
    assert_eq!(result("undefined"), Ok(None));
    assert_eq!(result("1;\nask('no')"), Err((2, "Not that.".into())));
    assert_eq!(result("1;\n2;\nnowhere()").unwrap_err().0, 3);
    let missing = run(
        Path::new("/nowhere"),
        "",
        "1",
        |_, _| Ok(String::new()),
        || false,
        true,
    );
    assert!(
        missing
            .unwrap_err()
            .1
            .starts_with("Couldn’t run the script: ")
    );
}

#[test]
fn stopping_ends_a_script_whatever_it_is_doing() {
    for source in [
        "while (true) {}",
        // It asks again and again, whatever it is told.
        "while (true) { try { ask('more') } catch {} }",
    ] {
        let start = Instant::now();
        let stop = || start.elapsed() > Duration::from_millis(200);
        let calls = Cell::new(0);
        let answer = |_: &str, _: &str| {
            calls.set(calls.get() + 1);
            Ok("more".into())
        };
        let ended = run(program(), SETUP, source, answer, stop, false);
        assert_eq!(ended, Err((0, "The script was stopped.".into())));
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(calls.get() > 0, source.contains("ask"));
    }
}

#[test]
fn nothing_runs_on_when_the_app_is_gone() {
    let mut process = Command::new(program())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut message = 3u32.to_le_bytes().to_vec();
    for text in ["", "while (true) {}", ""] {
        message.extend((text.len() as u32).to_le_bytes());
        message.extend(text.as_bytes());
    }
    process.stdin.as_mut().unwrap().write_all(&message).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(process.try_wait().unwrap().is_none(), "it runs");
    drop(process.stdin.take());
    let start = Instant::now();
    while process.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(10) {
            process.kill().unwrap();
            panic!("it still runs");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
