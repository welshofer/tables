use super::*;
use serde_json::{Value as Json, json};

impl Window {
    fn agent(&mut self, tool: &str, args: Json) -> Result<Json, String> {
        let mut reply = Err(String::new());
        self.rt.frame(FRAME);
        self.rt
            .update(|s, tx| reply = agent::call(s, tool, args, Some("Claude"), tx));
        self.rt.frame(FRAME);
        reply
    }
}

#[test]
fn an_agent_finds_every_canvas_and_table() {
    let mut w = Window::open();
    w.menu("project-0", "duplicate");
    let all = w.agent("list_canvases", json!({})).unwrap();
    let canvases = all["canvases"].as_array().unwrap();
    let about = |i: usize, key: &str| canvases[i][key].clone();
    assert_eq!(
        (about(0, "open"), about(1, "open")),
        (json!(false), json!(true))
    );
    assert_eq!(about(1, "name"), "Sales overview copy");
    let table = &canvases[0]["tables"][0];
    assert_eq!(
        (&table["name"], &table["size"]),
        (&json!("Revenue"), &json!("A1:D6"))
    );
    // The same name twice: the one on the open canvas is meant, and an id is always exact.
    w.rt.click("table-0-B2");
    w.keys("5\n");
    let b2 = |w: &mut Window, table: &Json| {
        let args = json!({"table": table, "range": "B2"});
        w.agent("read_table", args).unwrap()["rows"][0][0].clone()
    };
    assert_eq!(b2(&mut w, &json!("revenue")), "$5.00");
    assert_eq!(b2(&mut w, &table["id"]), "$4,800.00");
    w.rt.click("new-canvas");
    w.keys("Empty\n");
    let args = json!({"table": "Revenue"});
    let several = w.agent("read_table", args).unwrap_err();
    assert!(several.starts_with("Several canvases have"), "{several}");
    let none = w
        .agent("read_table", json!({"table": "Costs"}))
        .unwrap_err();
    assert!(none.contains("list_canvases"), "{none}");
}

#[test]
fn an_agent_reads_what_shows_and_what_was_entered() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet.enter(Pos::new(0, 1), "3/1/2026");
        t.sheet.enter(Pos::new(0, 2), "TRUE");
        t.sheet.enter(Pos::new(0, 3), "=1/0");
        t.sheet.set_note(B2, Some("Checked"));
        t.sheet.restyle(Rect::cell(B2), |style| style.bold = true);
        (t.hidden_rows, t.hidden_cols) = ([4].into(), [2].into());
        p.recalculate();
    });
    let read = |w: &mut Window, args: Json| w.agent("read_table", args);
    let all = read(&mut w, json!({"table": "Revenue"})).unwrap();
    assert_eq!(
        (&all["range"], &all["canvas"]),
        (&json!("A1:D6"), &json!("Sales overview"))
    );
    assert_eq!(
        all["rows"][1],
        json!(["Mar 1, 2026", "$4,800.00", "$1,900.00", "$2,900.00"])
    );
    assert_eq!(all["inputs"]["D2"], "=B2-C2");
    assert_eq!(
        (&all["header_row"], &all["notes"]),
        (&json!(true), &json!({"B2": "Checked"}))
    );
    assert_eq!(
        (&all["hidden_rows"], &all["hidden_columns"]),
        (&json!([5]), &json!(["C"]))
    );
    assert!(all.get("styles").is_none() && all.get("more").is_none());

    let args = json!({"table": "Revenue", "range": "A2:B4", "plain": true, "styles": true});
    let part = read(&mut w, args).unwrap();
    let rows = json!([["2026-03-01", 4800], [true, 3200], ["#DIV/0!", 2400]]);
    assert_eq!(part["rows"], rows);
    assert_eq!(part["styles"]["B2"]["bold"], true);

    // Past the edge there is nothing, and what isn't there is an error that helps.
    let args = json!({"table": "Revenue", "range": "C5:Z99"});
    assert_eq!(read(&mut w, args).unwrap()["range"], "C5:D6");
    for (range, says) in [("F9", "only has the cells A1:D6"), ("two", "isn’t a range")] {
        let error = read(&mut w, json!({"table": "Revenue", "range": range})).unwrap_err();
        assert!(error.contains(says), "{error}");
    }
    assert!(read(&mut w, json!({"table": "Revenue", "colour": 1})).is_err());

    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[1];
        (t.cols, t.rows) = (10, 700);
        t.sheet.enter(Pos::new(9, 699), "end");
        p.recalculate();
    });
    let long = read(&mut w, json!({"table": "Summary"})).unwrap();
    assert_eq!(long["rows"].as_array().unwrap().len(), 500);
    assert_eq!(long["more"], "Read A501:J700 for the rest.");
}

#[test]
fn times_and_moments_are_read_as_programs_write_them() {
    let mut w = Window::open();
    w.rt.click("add-table");
    for (at, input) in [
        ("A1", "2:30 PM"),
        ("B1", "3/1/2026 14:05"),
        ("C1", "3/1/2026"),
        ("A2", "00:00"),
        ("B2", "26:05"),
        ("C2", "24:00:00"),
    ] {
        w.rt.click(&format!("table-2-{at}"));
        w.keys(&format!("{input}\n"));
        w.rt.click("table-2-D3");
    }
    let name = w.rt.state.project().tables[2].name.clone();
    let args = json!({"table": name, "plain": true});
    let rows = w.agent("read_table", args).unwrap()["rows"].clone();
    assert_eq!(
        rows,
        json!([
            ["14:30:00", "2026-03-01T14:05:00", "2026-03-01"],
            ["00:00:00", "26:05:00", "24:00:00"]
        ])
    );
    // From a quarter to ten back to nine.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let sheet = &mut p.tables[2].sheet;
        sheet.enter(Pos::new(1, 1), "=TIME(9,0,0)-TIME(9,45,0)");
        p.recalculate();
    });
    let args = json!({"table": name, "range": "B2", "plain": true});
    assert_eq!(
        w.agent("read_table", args).unwrap()["rows"],
        json!([["-0:45:00"]])
    );
}

#[test]
fn the_server_speaks_for_canvas_and_knows_every_tool() {
    let mut client = None;
    let mut ask = |method: &str, params: Json| {
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let reply = crate::mcp::respond(&agent::SERVICE, &request, &mut client);
        reply.unwrap()["result"].clone()
    };
    let info = json!({"name": "claude-code", "version": "2"});
    let hello = ask(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "clientInfo": info}),
    );
    assert_eq!(hello["serverInfo"]["name"], "tables-canvas");
    assert_eq!(hello["protocolVersion"], "2025-06-18");
    let about = hello["instructions"].as_str().unwrap();
    assert!(about.contains("Revenue::B2") && about.contains(" COLUMNS,"));
    assert!(!about.contains(" COLUMN,"));
    let tools = ask("tools/list", json!({}))["tools"].clone();
    assert_eq!(client.as_deref(), Some("claude-code"));
    let mut w = Window::open();
    for tool in tools.as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        let known = w.agent(name, json!({"nonsense": 1})).unwrap_err();
        assert!(!known.starts_with("There is no tool"), "{name}: {known}");
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    }
}

#[test]
fn what_an_agent_writes_is_entered_as_if_typed_and_is_one_step() {
    let mut w = Window::open();
    let rows = json!([
        ["Online", "$5,000", null, true],
        ["", 3300, "=b3*2", "'007"]
    ]);
    let args = json!({"table": "Revenue", "start": "A2", "rows": rows});
    let wrote = w.agent("write_cells", args).unwrap();
    assert_eq!(
        (&wrote["range"], &wrote["size"]),
        (&json!("A2:D3"), &json!("A1:D6"))
    );
    assert_eq!(wrote["results"], json!({"C3": "$6,600.00"}));
    assert!(wrote.get("errors").is_none(), "{wrote}");
    let shown = |w: &Window, at: Pos| w.rt.state.project().results.display(0, at);
    let at = |col, row| Pos::new(col, row);
    // Untouched, emptied, and kept in the cell's own format.
    assert_eq!(w.input(0, 2, 1), "$1900");
    assert_eq!(w.input(0, 0, 2), "");
    assert_eq!(shown(&w, at(1, 2)), "$3,300.00");
    assert_eq!(
        (shown(&w, at(3, 1)), shown(&w, at(3, 2))),
        ("TRUE".into(), "007".into())
    );
    let said = w.rt.state.said.as_ref().map(|said| said.message.as_str());
    assert_eq!(said, Some("Claude wrote 7 cells in “Revenue”."));

    // An error anywhere on the canvas is news.
    w.rt.update(|s, _| {
        s.project_mut().tables[0].hidden_rows.insert(3);
    });
    let args = json!({"table": "Revenue", "start": "B4", "rows": [["=1/0"]]});
    let wrote = w.agent("write_cells", args).unwrap();
    assert_eq!(wrote["hidden_rows"], json!([4]));
    let errors = &wrote["errors"];
    assert!(
        errors["B4"].as_str().unwrap().starts_with("#DIV/0! "),
        "{errors}"
    );
    assert!(errors.get("Summary::B2").is_some(), "{errors}");

    w.shortcut('z');
    assert_eq!(w.input(0, 1, 3), "$2400");
    assert_eq!(w.input(0, 1, 1), "$5,000");
    // Showing the row again was a step of its own.
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!((w.input(0, 0, 2), w.input(0, 1, 1)), ("Retail", "$4800"));
}

#[test]
fn a_number_from_an_agent_is_the_value_itself() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let sheet = &mut s.project_mut().tables[0].sheet;
        sheet.restyle(Rect::cell(B2), |style| style.format = Format::Percent);
        sheet.restyle(Rect::cell(Pos::new(1, 2)), |style| {
            style.format = Format::Text
        });
    });
    let write = |w: &mut Window, rows: Json| {
        let args = json!({"table": "Revenue", "start": "B2", "rows": rows});
        w.agent("write_cells", args).unwrap();
        let args = json!({"table": "Revenue", "range": "B2:B3", "plain": true});
        w.agent("read_table", args).unwrap()["rows"].clone()
    };
    // What was read can be written back.
    assert_eq!(
        write(&mut w, json!([[0.07], ["=1+1"]])),
        json!([[0.07], ["=1+1"]])
    );
    assert_eq!(w.rt.state.project().results.display(0, B2), "7%");
    assert_eq!(write(&mut w, json!([["7"], [5]])), json!([[0.07], ["5"]]));
    // A fraction of a second isn't lost on the way through a date.
    w.rt.update(|s, _| {
        let sheet = &mut s.project_mut().tables[0].sheet;
        sheet.restyle(Rect::cell(B2), |style| style.format = Format::Date);
    });
    write(&mut w, json!([[46000.000_001]]));
    let value = w.rt.state.project().results.value(0, B2);
    assert_eq!(value, crate::engine::Value::Num(46000.000_001));
}

#[test]
fn an_agent_hears_only_of_formulas_it_wrote_and_how_many_there_are() {
    let mut w = Window::open();
    let rows: Vec<_> = (0..150).map(|_| ["=1+1", "=1/0"]).collect();
    let args = json!({"table": "Revenue", "start": "E1", "rows": rows});
    let made = w.agent("write_cells", args).unwrap();
    let len = |json: &Json| json.as_object().unwrap().len();
    assert_eq!(
        (len(&made["results"]), &made["more_results"]),
        (100, &json!(200))
    );
    assert_eq!(
        (len(&made["errors"]), &made["more_errors"]),
        (100, &json!(50))
    );
    let args = json!({"table": "Revenue", "start": "E1", "rows": [[null, null, "=2+2"]]});
    let wrote = w.agent("write_cells", args).unwrap();
    assert_eq!(wrote["results"], json!({"G1": "4"}));
}

#[test]
fn a_whole_column_stays_selected_when_the_table_gets_longer() {
    let mut w = Window::open();
    w.menu("table-0-col-0", "filter:0:1");
    w.rt.click("table-0-col-1");
    let whole = |rows: u32| Rect::new(Pos::new(1, 0), Pos::new(1, rows - 1));
    assert_eq!(w.rt.state.project().range(), whole(6));
    let args = json!({"table": "Revenue", "start": "A8", "rows": [["Web"]]});
    let wrote = w.agent("write_cells", args).unwrap();
    assert_eq!(wrote["hidden_rows"], json!([8]));
    assert_eq!(w.rt.state.project().range(), whole(8));
}

#[test]
fn what_is_found_follows_what_an_agent_writes() {
    let mut w = Window::open();
    w.rt.click("table-0-D5");
    w.shortcut('f');
    w.keys("online");
    w.keys("\n");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(0, 1)));
    let args = json!({"table": "Revenue", "start": "A2", "rows": [["Web"], ["Online"]]});
    w.agent("write_cells", args).unwrap();
    w.keys("\n");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(0, 2)));
}

#[test]
fn an_agent_hears_why_it_cannot_write() {
    let mut w = Window::open();
    let write = |w: &mut Window, start: &str, rows: Json| {
        let args = json!({"table": "Revenue", "start": start, "rows": rows});
        w.agent("write_cells", args).unwrap_err()
    };
    w.rt.update(|s, _| s.project_mut().tables[0].footer = true);
    for (start, rows, says) in [
        ("B2:C3", json!([[1]]), "isn’t a cell"),
        ("nowhere", json!([[1]]), "isn’t a cell"),
        ("B2", json!([]), "no cells"),
        ("B2", json!([[], []]), "no cells"),
        ("CV2000", json!([[null], [null]]), "no cells"),
        ("B2", json!([[{"a": 1}]]), "A cell holds text"),
        ("A6", json!([[1], [2]]), "is the footer"),
        ("CV1", json!([[1, 2]]), "beyond CV2000"),
        ("A2001", json!([[1]]), "beyond CV2000"),
        ("ZZZ9999999", json!([[1]]), ""),
    ] {
        let error = write(&mut w, start, rows);
        assert!(error.contains(says), "{start}: {error}");
    }
    // Nothing changes under someone's hands: a filter could even move what they type elsewhere.
    w.rt.click("table-0-B2");
    w.keys("12");
    let typing = write(&mut w, "C2", json!([[7]]));
    assert!(typing.contains("typing in B2 of “Revenue”"), "{typing}");
    w.keys("\n");
    w.rt.update(|s, tx| s.show_quick(tx));
    let choosing = write(&mut w, "C2", json!([[7]]));
    assert!(
        choosing.contains("in the middle of something"),
        "{choosing}"
    );
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "12");
    // A rule for the selected cells, which a filter could move.
    w.rt.update(|s, tx| s.show_rules(tx));
    w.rt.frame(FRAME);
    let typing = write(&mut w, "C2", json!([[7]]));
    assert!(typing.contains("in the middle of something"), "{typing}");
    w.rt.update(|s, _| s.inspector = false);

    let (x, y) = w.at("table-1-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 40.0, y + 40.0);
    w.rt.frame(FRAME);
    let moving = write(&mut w, "A2", json!([["x"]]));
    assert!(moving.contains("in the middle of something"), "{moving}");
    w.rt.pointer_up(x + 40.0, y + 40.0);
    w.rt.frame(FRAME);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 1)),
        "Online"
    );
}

#[test]
fn an_agent_is_called_what_it_calls_itself() {
    let called = ["claude-code", "Claude Desktop", "élan", "--"].map(|c| agent::spoken(Some(c)));
    let names = ["Claude Code", "Claude Desktop", "Élan", "An agent"];
    assert_eq!(
        (
            called.each_ref().map(String::as_str),
            agent::spoken(None).as_str()
        ),
        (names, "An agent")
    );
}

#[test]
fn an_agent_writes_on_another_canvas_while_someone_types_on_this_one() {
    let mut w = Window::open();
    w.rt.click("new-canvas");
    w.keys("Empty\n");
    w.rt.click("add-table");
    w.keys("12");
    let args = json!({"table": "Revenue", "start": "A2", "rows": [["Web"]]});
    w.agent("write_cells", args).unwrap();
    assert_eq!(w.rt.state.current, 1);
    // Who did it can be read once the typing is done, also if that happens on the way there.
    w.rt.click("project-0");
    w.rt.frame(6.0);
    let said = w.rt.state.said.as_ref().map(|said| said.message.as_str());
    assert_eq!(said, Some("Claude wrote 1 cell in “Revenue”."));
    // Undo takes back what was typed, and then goes where the agent was.
    for at in [(1, "Web"), (0, "Online")] {
        w.shortcut('z');
        let sheet = &w.rt.state.projects[0].tables[0].sheet;
        assert_eq!((w.rt.state.current, sheet.input(Pos::new(0, 1))), at);
    }
}

#[test]
fn an_agent_makes_a_table_in_a_free_place() {
    let mut w = Window::open();
    let rows = json!([
        ["Item", "A longer description of it"],
        ["Rent", 1200],
        ["Total", "=SUM(B2:B2)"]
    ]);
    let args = json!({"name": " Costs ", "rows": rows, "footer_row": true});
    let made = w.agent("create_table", args.clone()).unwrap();
    assert_eq!(
        (&made["name"], &made["size"]),
        (&json!("Costs"), &json!("A1:B3"))
    );
    assert_eq!(made["results"], json!({"B3": "1200"}));
    let project = w.rt.state.project();
    let t = &project.tables[2];
    assert!(t.sheet.header && t.footer && !t.header_col);
    assert!(t.sheet.width(1) > t.sheet.width(0), "{}", t.sheet.width(1));
    let [x, y] = t.position.get();
    let [tw, th] = t.size();
    for other in &project.tables[..2] {
        let ([ox, oy], [ow, oh]) = (other.position.get(), other.size());
        assert!(x >= ox + ow || ox >= x + tw || y >= oy + oh || oy >= y + th);
    }
    assert_eq!(project.active.0, 1, "What is selected stays selected");
    assert!(w.rt.find("table-2-B3").is_some(), "It is in view");

    let error = w.agent("create_table", args).unwrap_err();
    assert!(error.contains("already has a table"), "{error}");
    for (name, rows) in [
        (" ", json!([])),
        ("Wide", json!([vec![1; 101]])),
        ("Only a footer", json!([["Total", 0]])),
    ] {
        let args = json!({"name": name, "rows": rows, "footer_row": true});
        assert!(w.agent("create_table", args).is_err(), "{name}");
    }
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables.len(), 2);
    // Empty rows are there to be filled in.
    for (name, rows, size) in [
        (
            "Form",
            json!([["Name", null], [null, null], ["", ""]]),
            "A1:B3",
        ),
        ("Grid", json!([[null, null, null]]), "A1:C1"),
        ("Blank", json!([[], []]), "A1:D6"),
    ] {
        let args = json!({"name": name, "rows": rows});
        assert_eq!(w.agent("create_table", args).unwrap()["size"], size);
    }
}

#[test]
fn a_new_table_never_moves_the_view_of_someone_at_work() {
    let mut w = Window::open();
    let make = |w: &mut Window, name: &str, canvas: Option<&str>| {
        let args = json!({"name": name, "canvas": canvas});
        w.agent("create_table", args).unwrap();
    };
    // Something fills the window, so the free place is outside.
    let pan = |w: &Window| w.rt.state.project().pan.get();
    w.rt.update(|s, _| s.in_front = || true);
    let before = pan(&w);
    for name in ["One", "Two", "Three", "Four"] {
        make(&mut w, name, None);
    }
    assert_eq!(pan(&w), before);
    w.rt.update(|s, _| s.in_front = || false);
    make(&mut w, "Five", None);
    assert_ne!(pan(&w), before);

    // A canvas nobody is looking at stays where it was left, and undo goes there.
    w.rt.click("new-canvas");
    w.keys("Empty\n");
    make(&mut w, "Six", Some("sales overview"));
    let s = &w.rt.state;
    assert_eq!((s.current, s.projects[0].tables.len()), (1, 8));
    w.shortcut('z');
    let s = &w.rt.state;
    assert_eq!((s.current, s.projects[0].tables.len()), (0, 7));
}
