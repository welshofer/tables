//! Confirm an exact local snapshot, check the remote baseline, then patch only edited cells.

use serde_json::json;

use super::*;

const UNCERTAIN: &str = "Couldn’t verify the write. Refresh before sending again.";

pub(super) struct Preview {
    snapshot: Sheet,
    message: String,
    body: String,
}

pub(super) fn batch(
    link: &Link,
    local: &BTreeMap<Pos, Input>,
) -> Result<(String, usize, usize), String> {
    if local.len() > 50_000 {
        return Err("Use at most 50,000 entries in a linked table.".into());
    }
    let mut requests = Vec::new();
    let mut clears = 0;
    let positions: BTreeSet<_> = link.base.keys().chain(local.keys()).collect();
    for p in positions {
        let new = local.get(p);
        if link.base.get(p) == new {
            continue;
        }
        if requests.len() >= 500 {
            return Err("Send at most 500 changed cells at a time.".into());
        }
        let value = match new {
            Some(input) => json!({"userEnteredValue":input}),
            None => {
                clears += 1;
                json!({})
            }
        };
        requests.push(json!({"updateCells":{
            "start":{"sheetId":link.tab.gid,"rowIndex":p.row,"columnIndex":p.col},
            "rows":[{"values":[value]}],
            "fields":"userEnteredValue"
        }}));
    }
    let count = requests.len();
    let body = json!({"requests":requests}).to_string();
    if body.len() > 512 * 1024 {
        return Err("Send a smaller set of changes (up to 512 KB).".into());
    }
    Ok((body, count, clears))
}

fn publish(
    base: &BTreeMap<Pos, Input>,
    local: &BTreeMap<Pos, Input>,
    mut read: impl FnMut() -> Result<Remote, String>,
    write: impl FnOnce() -> Result<Json, String>,
) -> Result<Remote, String> {
    if read()?.cells != *base {
        return Err("Google changed. Refresh before sending.".into());
    }
    write().map_err(|e| format!("{e} {UNCERTAIN}"))?;
    let checked = read().map_err(|_| UNCERTAIN)?;
    if checked.cells != *local {
        return Err(UNCERTAIN.into());
    }
    Ok(checked)
}

pub(super) fn send_with(
    tab: &Tab,
    base: &BTreeMap<Pos, Input>,
    local: &BTreeMap<Pos, Input>,
    body: &str,
    send: impl Fn(&str, Method<'_>) -> Result<Json, String>,
) -> Result<Remote, String> {
    let url = format!(
        "https://sheets.googleapis.com/v4/spreadsheets/{}:batchUpdate",
        tab.book
    );
    publish(
        base,
        local,
        || tab.read_with(|url, range| send(url, Method::Get(range))),
        || send(&url, Method::Post(body)),
    )
}

impl App {
    pub(super) fn review_send(&mut self, tx: &mut Tx) {
        self.settle(tx);
        let doc = self.doc_mut();
        let Some(link) = &mut doc.google else { return };
        if link.pending.is_some() || link.preview.is_some() {
            return;
        }
        link.error = None;
        link.notice = None;
        match batch(link, &inputs(&doc.sheet)) {
            Ok((_, 0, _)) => link.notice = Some("No changes to send"),
            Ok((body, count, clears)) => {
                let message = format!(
                    "Send to “{}” in Google Sheets? {count} cell changes, including {clears} clears. Matches by address, not by row name.",
                    link.title
                );
                link.outgoing = Some(Preview {
                    snapshot: doc.sheet.clone(),
                    message,
                    body,
                });
            }
            Err(e) => link.error = Some(e),
        }
    }

    pub(super) fn confirm_send(&mut self, tx: &mut Tx) {
        let editing = self.editing.is_some();
        let doc = self.doc_mut();
        let Some(link) = &mut doc.google else { return };
        let Some(preview) = link.outgoing.take() else {
            return;
        };
        if editing || doc.sheet != preview.snapshot || link.pending.is_some() {
            link.error = Some("Your table changed. Review the changes again.".into());
            return;
        }
        let (tab, base, local) = (link.tab.clone(), link.base.clone(), inputs(&doc.sheet));
        let (send, recv) = channel();
        link.pending = Some(recv);
        link.writing = true;
        std::thread::spawn(move || {
            let result = access_token().and_then(|token| {
                send_with(&tab, &base, &local, &preview.body, |url, method| {
                    request(&token, url, method)
                })
            });
            let _ = send.send(result);
        });
        tx.wake_at(tx.clock() + 0.1);
    }
}

pub(super) fn confirmation(t: &Theme, preview: &Preview) -> El {
    col()
        .w_full()
        .px(12.0)
        .py(6.0)
        .fill(t.sidebar)
        .child(
            text(preview.message.clone())
                .font(font(12.0, 500.0))
                .wrap()
                .color(t.text),
        )
        .child(
            row()
                .gap(12.0)
                .child(
                    button(t, "google-send", "Send to Google Sheets")
                        .preserve_focus_on_press(true)
                        .px(10.0)
                        .fill(t.accent)
                        .child(
                            text("Send to Google")
                                .font(font(12.0, 600.0))
                                .color(t.on_accent),
                        )
                        .on_press(App::confirm_send),
                )
                .child(
                    button(t, "google-cancel-send", "Cancel Send")
                        .preserve_focus_on_press(true)
                        .child(text("Cancel").font(font(12.0, 500.0)).color(t.text))
                        .on_press(|s: &mut App| {
                            if let Some(link) = &mut s.doc_mut().google {
                                link.outgoing = None;
                            }
                        }),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(cells: BTreeMap<Pos, Input>) -> Remote {
        Remote {
            formats: BTreeMap::new(),
            title: "Budget".into(),
            cells,
        }
    }

    #[test]
    fn google_write_patches_only_confirmed_typed_inputs() {
        let mut rt = crate::build(|| App::with(rune::prefs::Prefs::memory()))
            .headless_runtime((900.0, 600.0), rune::Env::new(false, 2.0));
        let (send, recv) = channel();
        rt.state.google.pending = Some((
            Tab {
                book: "test".into(),
                gid: 42,
            },
            recv,
        ));
        let (a, b, c, d) = (
            Pos::new(0, 0),
            Pos::new(1, 0),
            Pos::new(2, 0),
            Pos::new(3, 0),
        );
        let original = BTreeMap::from([(a, Input::Bool(true)), (b, Input::Number(1.0))]);
        send.send(Ok(remote(original.clone()))).unwrap();
        rt.frame(0.1);
        rt.update(|s, tx| {
            s.change(tx, |sheet| {
                sheet.enter(b, "");
                sheet.enter(c, "'=1+1");
                sheet.enter(d, "=2+3");
            })
        });
        rt.frame(0.1);
        rt.click("google-review");
        rt.frame(0.1);
        let preview = rt
            .state
            .doc()
            .google
            .as_ref()
            .unwrap()
            .outgoing
            .as_ref()
            .unwrap();
        let body: Json = serde_json::from_str(&preview.body).unwrap();
        let requests = body["requests"].as_array().unwrap();
        assert_eq!(requests.len(), 3);
        assert_eq!(
            requests[0]["updateCells"],
            json!({"start":{"sheetId":42,"rowIndex":0,"columnIndex":1},"rows":[{"values":[{}]}],"fields":"userEnteredValue"})
        );
        let input =
            |i: usize| &requests[i]["updateCells"]["rows"][0]["values"][0]["userEnteredValue"];
        assert_eq!(input(1), &json!({"stringValue":"=1+1"}));
        assert_eq!(input(2), &json!({"formulaValue":"=2+3"}));
        rt.update(|s, tx| s.change(tx, |sheet| sheet.enter(b, "newer")));
        rt.click("google-send");
        rt.frame(0.1);
        let link = rt.state.doc().google.as_ref().unwrap();
        assert!(link.error.as_ref().unwrap().contains("changed"));
        assert!(link.pending.is_none());
        assert!(link.base == original);
    }

    #[test]
    fn google_write_completion_does_not_claim_newer_edits() {
        let mut rt = crate::build(|| App::with(rune::prefs::Prefs::memory()))
            .headless_runtime((1000.0, 700.0), rune::Env::new(false, 2.0));
        let (send, recv) = channel();
        rt.state.google.pending = Some((
            Tab {
                book: "test".into(),
                gid: 0,
            },
            recv,
        ));
        send.send(Ok(remote(BTreeMap::new()))).unwrap();
        rt.frame(0.1);
        let p = Pos::new(0, 0);
        let mut complete = |n, status: &str| {
            let (send, recv) = channel();
            let link = rt.state.doc_mut().google.as_mut().unwrap();
            link.pending = Some(recv);
            link.writing = true;
            rt.update(|s, tx| s.change(tx, |sheet| sheet.enter(p, "2")));
            send.send(Ok(remote(BTreeMap::from([(p, Input::Number(n))]))))
                .unwrap();
            rt.frame(0.1);
            assert!(rt.elements().iter().any(|e| {
                e.key.as_deref() == Some("google-status")
                    && e.label.as_deref() == Some(&format!("{status} · Budget"))
            }));
        };
        complete(1.0, "Unsent changes");
        complete(2.0, "Sent to Google");
        rt.update(|s, tx| s.undo(tx, false));
        assert_eq!(
            rt.state.doc().google.as_ref().unwrap().notice,
            Some("Local changes")
        );
    }

    #[test]
    fn google_write_checks_both_sides_of_the_request() {
        let base = BTreeMap::new();
        let local = BTreeMap::from([(Pos::new(1, 0), Input::Bool(true))]);
        assert!(
            publish(
                &base,
                &local,
                || Ok(remote(local.clone())),
                || panic!("stale write")
            )
            .is_err()
        );
        let mut events = vec![Ok(remote(local.clone())), Ok(remote(base.clone()))];
        let result = publish(&base, &local, || events.pop().unwrap(), || Ok(json!({}))).unwrap();
        assert!(result.cells == local);
        let result = publish(&base, &local, || Ok(remote(base.clone())), || Ok(json!({})));
        assert!(matches!(result, Err(e) if e == UNCERTAIN));
    }
}
