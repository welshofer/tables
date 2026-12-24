//! Exercise system curl and both Sheets wire formats on loopback, without Google credentials.

use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpListener};
use std::time::{Duration, Instant};

use serde_json::json;

use super::*;

// Test workers cannot request credentials or send requests to a real account.
pub(super) fn local_only(
    fixture: Option<SocketAddr>,
    job: impl FnOnce(&Request<'_>) -> Result<Remote, String>,
) -> Result<Remote, String> {
    let address = fixture
        .filter(|a| a.ip().is_loopback())
        .ok_or("No local Sheets fixture")?;
    job(&|url, method| {
        let path = url.strip_prefix("https://sheets.googleapis.com/").unwrap();
        request("local-fixture", &format!("http://{address}/{path}"), method)
    })
}

fn serve(listener: TcpListener, live: bool) {
    listener.set_nonblocking(true).unwrap();
    let start = Instant::now();
    let mut value = json!({"numberValue":4});
    // Live mode additionally reads the tab immediately after explicit consent.
    let consent = live.then_some([0, 1]).into_iter().flatten();
    for step in (0..2).chain(consent).chain(2..9) {
        let mut stream = loop {
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(start.elapsed() < Duration::from_secs(15));
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("{e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut input = BufReader::new(&stream);
        let mut path = String::new();
        input.read_line(&mut path).unwrap();
        let mut length = 0;
        let mut authorized = false;
        for header in input.by_ref().lines() {
            let header = header.unwrap().to_lowercase();
            if header.is_empty() {
                break;
            }
            if let Some(n) = header.strip_prefix("content-length: ") {
                length = n.parse().unwrap();
            }
            authorized |= header == "authorization: bearer local-fixture";
        }
        assert!(authorized);
        let properties = json!({"sheetId":42,"title":"A&B"});
        let response = if step == 4 {
            assert!(path.starts_with("POST /v4/spreadsheets/fixture:batchUpdate "));
            assert!(length < 2048);
            let mut bytes = vec![0; length];
            input.read_exact(&mut bytes).unwrap();
            let body: Json = serde_json::from_slice(&bytes).unwrap();
            let patch = &body["requests"][0]["updateCells"];
            assert_eq!(
                patch["start"],
                json!({"sheetId":42,"rowIndex":0,"columnIndex":0})
            );
            assert_eq!(patch["fields"], "userEnteredValue");
            value = patch["rows"][0]["values"][0]["userEnteredValue"].clone();
            if live {
                assert_eq!(value, json!({"numberValue":8.0}));
            } else {
                assert_eq!(value, json!({"stringValue":"Q1 \"report\"\nNotes"}));
            }
            json!({"spreadsheetId":"fixture","replies":[{}]})
        } else {
            assert!(path.starts_with("GET /v4/spreadsheets/fixture?fields="));
            let mut tab = json!({"properties":properties});
            if matches!(step, 1 | 3 | 6 | 8) {
                assert!(path.contains("ranges=%27A%26B%27"), "{path}");
                if step == 8 {
                    value = json!({"formulaValue":"=4+3"});
                }
                tab["data"] = json!([{"rowData":[{"values":[{"userEnteredValue":value}]}]}]);
            }
            json!({"spreadsheetId":"fixture","sheets":[tab]})
        };
        let body = response.to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    }
}

#[test]
fn google_native_transport_round_trip() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || serve(listener, false));
    let tab = Tab::parse("https://docs.google.com/spreadsheets/d/fixture/edit#gid=42").unwrap();
    let send = |url: &str, method: Method<'_>| {
        let path = url.strip_prefix("https://sheets.googleapis.com/").unwrap();
        request("local-fixture", &format!("http://{address}/{path}"), method)
    };
    let read = || tab.read_with(|url, range| send(url, Method::Get(range)));
    let mut rt = crate::build(|| App::with(rune::prefs::Prefs::memory()))
        .headless_runtime((960.0, 660.0), rune::Env::new(false, 2.0));
    let (tx, rx) = channel();
    rt.state.google.pending = Some((tab.clone(), rx));
    tx.send(read()).unwrap();
    rt.frame(0.1);
    let a = Pos::new(0, 0);
    assert_eq!(rt.state.calc.value(a), Value::Num(4.0));
    rt.update(|s, tx| s.change(tx, |sheet| sheet.enter(a, "Q1 \"report\"\nNotes")));
    let local = inputs(rt.state.sheet());
    let link = rt.state.doc().google.as_ref().unwrap();
    let (body, positions, _) = write::batch(link, &local).unwrap();
    assert_eq!(positions, [a]);
    let verified = write::send_with(&tab, &link.base, &local, &body, send).unwrap();
    assert!(verified.cells == local);
    let (tx, rx) = channel();
    let link = rt.state.doc_mut().google.as_mut().unwrap();
    link.pending = Some(rx);
    link.writing = true;
    tx.send(Ok(verified)).unwrap();
    rt.frame(0.1);
    let (tx, rx) = channel();
    rt.state.doc_mut().google.as_mut().unwrap().pending = Some(rx);
    tx.send(read()).unwrap();
    rt.frame(0.1);
    assert_eq!(rt.state.calc.value(a), Value::Num(7.0));
    assert!(
        curl()
            .get_args()
            .all(|a| !a.to_string_lossy().contains("fixture"))
    );
    server.join().unwrap();
}

#[test]
fn google_live_from_open_through_verified_send_and_sync_now() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || serve(listener, true));
    let mut rt = crate::build(|| App::with(rune::prefs::Prefs::memory()))
        .headless_runtime((960.0, 660.0), rune::Env::new(false, 2.0));
    rt.state.google.fixture = Some(address);
    rt.frame(0.1);
    let wait = |rt: &mut rune::Runtime<App>, ready: fn(&App) -> bool| {
        let start = Instant::now();
        while !ready(&rt.state) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "Sheets job timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
            rt.frame(0.02);
        }
    };
    let type_text = |rt: &mut rune::Runtime<App>, text: &str| {
        rt.key(rune::KeyEvent::from(Key::Text(text.into())));
        rt.frame(0.02);
    };
    rt.update(|s, tx| assert!(s.command("google", tx)));
    rt.frame(0.1);
    rt.click("google-url");
    type_text(
        &mut rt,
        "https://docs.google.com/spreadsheets/d/fixture/edit#gid=42",
    );
    rt.click("google-open");
    wait(&mut rt, |s| s.doc().google.is_some());
    let a = Pos::new(0, 0);
    assert_eq!(rt.state.calc.value(a), Value::Num(4.0));
    assert!(rt.find("google-sync-now").is_none());
    rt.click("google-live");
    rt.frame(0.1);
    rt.click("google-enable");
    wait(&mut rt, |s| {
        s.doc().google.as_ref().unwrap().notice == Some("Refreshed from Google")
    });
    for text in ["6", "8"] {
        type_text(&mut rt, text);
        rt.key(rune::KeyEvent::from(Key::Enter));
        rt.frame(0.05);
        rt.key(rune::KeyEvent::from(Key::Up));
        rt.frame(0.05);
    }
    assert!(rt.state.doc().google.as_ref().unwrap().pending.is_none());
    wait(&mut rt, |s| {
        s.doc().google.as_ref().unwrap().notice == Some("Sent to Google")
    });
    assert_eq!(rt.state.sheet().input(a), "8");
    assert!(rt.state.doc().google.as_ref().unwrap().pending.is_none());
    rt.click("google-sync-now");
    assert!(
        rt.state.doc().google.as_ref().unwrap().pending.is_some(),
        "Sync Now must start the read without waiting for the next poll"
    );
    wait(&mut rt, |s| s.sheet().input(Pos::new(0, 0)) == "=4+3");
    assert_eq!(rt.state.calc.value(a), Value::Num(7.0));
    rt.click("google-pause");
    rt.frame(0.1);
    rt.update(|s, tx| s.undo(tx, false));
    assert_eq!(rt.state.sheet().input(a), "8");
    assert!(!rt.state.doc().google.as_ref().unwrap().live.active());
    server.join().unwrap();
}
