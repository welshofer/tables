//! Confirm an exact local snapshot, check the remote baseline, then patch only edited cells.

use serde_json::json;

use super::*;

const UNCERTAIN: &str = "Couldn’t verify the write. Refresh before sending again.";

pub(super) struct Preview {
    snapshot: Sheet,
    message: String,
    body: String,
    positions: Vec<Pos>,
    index: usize,
}

fn local_text_function(input: &str) -> Option<&'static str> {
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, '"' | '\'') {
            for end in chars.by_ref() {
                if end == c {
                    break;
                }
            }
        } else if c.is_ascii_alphabetic() || c == '_' {
            let mut name = c.to_ascii_uppercase().to_string();
            while let Some(c) =
                chars.next_if(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '.'))
            {
                name.push(c.to_ascii_uppercase());
            }
            while chars.next_if(|c| c.is_whitespace()).is_some() {}
            if chars.peek() == Some(&'(') {
                match name.as_str() {
                    "REGEXMATCH" | "REGEXEXTRACT" | "REGEXREPLACE" => {
                        return Some("Regular-expression");
                    }
                    "TEXTBETWEEN" => return Some("TEXTBETWEEN"),
                    _ => {}
                }
            }
        }
    }
    None
}

pub(super) fn batch(
    link: &Link,
    local: &BTreeMap<Pos, Input>,
) -> Result<(String, Vec<Pos>, usize), String> {
    if local
        .values()
        .any(|v| matches!(v, Input::Formula(f) if crate::engine::functions::local_duration(f)))
    {
        return Err(
            "Duration formulas can’t be sent to Google Sheets. Keep them in a local table.".into(),
        );
    }
    if let Some(kind) = local.values().find_map(|v| match v {
        Input::Formula(f) => local_text_function(f),
        _ => None,
    }) {
        return Err(format!(
            "{kind} formulas can’t be sent to Google Sheets. Keep them in a local table."
        ));
    }
    if local.len() > 50_000 {
        return Err("Use at most 50,000 entries in a linked table.".into());
    }
    let mut requests = Vec::new();
    let mut changed = Vec::new();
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
        changed.push(*p);
        requests.push(json!({"updateCells":{
            "start":{"sheetId":link.tab.gid,"rowIndex":p.row,"columnIndex":p.col},
            "rows":[{"values":[value]}],
            "fields":"userEnteredValue"
        }}));
    }
    let body = json!({"requests":requests}).to_string();
    if body.len() > 512 * 1024 {
        return Err("Send a smaller set of changes (up to 512 KB).".into());
    }
    Ok((body, changed, clears))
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
            Ok((_, positions, _)) if positions.is_empty() => {
                link.notice = Some("No changes to send")
            }
            Ok((body, positions, clears)) => {
                let message = format!(
                    "Send to “{}” (tab {}) by cell address? {} changes, including {clears} clears.",
                    link.title,
                    link.tab.gid,
                    positions.len()
                );
                link.outgoing = Some(Preview {
                    snapshot: doc.sheet.clone(),
                    message,
                    body,
                    positions,
                    index: 0,
                });
            }
            Err(e) => link.error = Some(e),
        }
    }

    pub(super) fn confirm_send(&mut self, tx: &mut Tx) {
        let editing = self.editing.is_some();
        let doc = &mut self.docs[self.open];
        let Some(link) = &mut doc.google else { return };
        let Some(preview) = link.outgoing.take() else {
            return;
        };
        if editing || doc.sheet != preview.snapshot || link.pending.is_some() {
            link.error = Some("Your table changed. Review the changes again.".into());
            return;
        }
        let (tab, base, local) = (link.tab.clone(), link.base.clone(), inputs(&doc.sheet));
        link.writing = true;
        link.pending = Some(self.google.worker(tx, move |send| {
            send_with(&tab, &base, &local, &preview.body, send)
        }));
    }
}

fn describe(value: &Input) -> String {
    match value {
        Input::Text(s) => Json::String(s.clone()).to_string(),
        Input::Bool(b) => b.to_string().to_uppercase(),
        Input::Number(n) => n.to_string(),
        Input::Formula(f) => f.clone(),
    }
}

pub(super) fn confirmation(t: &Theme, link: &Link, preview: &Preview) -> El {
    let p = preview.positions[preview.index];
    let before = link.base.get(&p).map_or_else(|| "Blank".into(), describe);
    let after = preview.snapshot.cell(p).and_then(Input::local);
    let after = after.as_ref().map_or_else(|| "Clear".into(), describe);
    let detail = format!("{p}: {before} → {after}");
    let field = |value: String| {
        text(value)
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .truncate()
            .font(font(12.0, 500.0))
            .color(t.text)
    };
    let step = |id, label: &'static str, back| {
        button(t, id, label)
            .preserve_focus_on_press(true)
            .px(5.0)
            .child(text(label).font(font(12.0, 500.0)).color(t.text))
            .on_press(move |s: &mut App| {
                if let Some(preview) = s
                    .doc_mut()
                    .google
                    .as_mut()
                    .and_then(|l| l.outgoing.as_mut())
                {
                    let n = preview.positions.len();
                    preview.index = if back {
                        (preview.index + n - 1) % n
                    } else {
                        (preview.index + 1) % n
                    };
                }
            })
    };
    col()
        .w_full()
        .px(12.0)
        .py(6.0)
        .gap(4.0)
        .fill(t.sidebar)
        .child(
            text(preview.message.clone())
                .font(font(12.0, 500.0))
                .wrap()
                .color(t.text),
        )
        .child(
            row()
                .w_full()
                .h(30.0)
                .px(6.0)
                .gap(6.0)
                .items_center()
                .radius(6.0)
                .fill(t.field)
                .child(
                    row()
                        .key("google-change")
                        .role("status")
                        .label(detail.clone())
                        .help(detail)
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(6.0)
                        .items_center()
                        .child(text(p.to_string()).font(font(12.0, 600.0)).color(t.muted))
                        .child(field(before).key("google-before"))
                        .child(text("→").font(font(12.0, 500.0)).color(t.muted))
                        .child(field(after).key("google-after")),
                )
                .children((preview.positions.len() > 1).then(|| {
                    row()
                        .gap(2.0)
                        .items_center()
                        .child(step("google-back", "Previous", true))
                        .child(
                            text(format!(
                                "{} / {}",
                                preview.index + 1,
                                preview.positions.len()
                            ))
                            .font(font(11.0, 500.0))
                            .color(t.muted),
                        )
                        .child(step("google-next", "Next", false))
                })),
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

    #[test]
    fn local_text_functions_classic_sending_refuses_without_clearing_remote_cells() {
        let at = Pos::new(0, 0);
        let link = Link {
            tab: Tab {
                book: "test".into(),
                gid: 42,
            },
            title: "Orders".into(),
            base: BTreeMap::from([(at, Input::Number(8.0))]),
            pending: None,
            preview: None,
            conflict: None,
            outgoing: None,
            writing: false,
            notice: None,
            live: live::Mode::Off,
            error: None,
        };
        let local = BTreeMap::from([(
            at,
            Input::Formula(r#"=textbetween(Shifts!A2,"[","]")"#.into()),
        )]);
        assert!(batch(&link, &local).unwrap_err().contains("TEXTBETWEEN"));
        assert_eq!(local_text_function(r#"="TEXTBETWEEN(""a"")""#), None);
        for formula in [
            r#"=REGEXMATCH("ID-42","ID-\d+")"#,
            r#"=REGEXEXTRACT(Shifts!A2,"ID-(\d+)")"#,
            r#"=REGEXREPLACE(Shifts!A2,"\d+",":$0")"#,
        ] {
            let local = BTreeMap::from([(at, Input::Formula(formula.into()))]);
            assert!(
                batch(&link, &local)
                    .unwrap_err()
                    .contains("Regular-expression")
            );
        }
    }

    fn remote(cells: BTreeMap<Pos, Input>) -> Remote {
        Remote {
            formats: BTreeMap::new(),
            title: "Budget".into(),
            cells,
        }
    }

    #[test]
    fn durations_classic_sync_refuses_without_clearing_remote_cells() {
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
        let at = Pos::new(0, 0);
        let original = BTreeMap::from([(at, Input::Number(8.0))]);
        send.send(Ok(remote(original.clone()))).unwrap();
        rt.frame(0.1);
        for formula in ["=IF(TRUE,DURATION(0,1,2),0)", "=Shifts!A2+DURATION(0,0,8)"] {
            rt.update(|s, tx| {
                s.change(tx, |sheet| {
                    sheet.enter(at, formula);
                    sheet.enter(Pos::new(1, 0), "=2+3");
                })
            });
            rt.click("google-review");
            let link = rt.state.doc().google.as_ref().unwrap();
            assert!(
                link.error
                    .as_deref()
                    .is_some_and(|s| s.contains("Duration"))
            );
            assert!(link.outgoing.is_none() && link.pending.is_none());
            assert!(link.base == original);
            rt.update(|s, tx| {
                s.doc_mut().google.as_mut().unwrap().live = live::Mode::On {
                    due: 0.0,
                    dirty: true,
                };
                s.poll_live(tx.clock(), tx);
            });
            let link = rt.state.doc().google.as_ref().unwrap();
            assert!(matches!(link.live, live::Mode::Off));
            assert!(link.outgoing.is_none() && link.pending.is_none());
            assert!(link.base == original);
            assert_eq!(rt.state.sheet().input(at), formula);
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
        rt.set_viewport((720.0, 420.0), 2.0);
        for (expected, action) in [
            ("B1: 1 → Clear", "google-back"),
            ("D1: Blank → =2+3", "google-back"),
            ("C1: Blank → \"=1+1\"", "google-next"),
            ("D1: Blank → =2+3", "google-cancel-send"),
        ] {
            rt.frame(0.1);
            let detail = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("google-change"))
                .unwrap();
            assert_eq!(detail.label.as_deref(), Some(expected));
            for key in ["google-before", "google-after"] {
                assert!(
                    rt.elements()
                        .iter()
                        .any(|e| e.key.as_deref() == Some(key) && e.rect[2] >= 45.0)
                );
            }
            assert!(detail.rect[2] > 80.0 && rt.find(action).unwrap().0 < 720.0);
            rt.click(action);
        }
        rt.frame(0.1);
        let link = rt.state.doc().google.as_ref().unwrap();
        assert!(link.outgoing.is_none() && link.pending.is_none() && link.base == original);
        rt.click("google-review");
        rt.frame(0.1);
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
