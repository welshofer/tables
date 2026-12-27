use super::*;
use serde_json::{Value as Json, json};

impl Window {
    fn agent(&mut self, tool: &str, args: Json) -> Result<Json, String> {
        let mut reply = Err(String::new());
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
