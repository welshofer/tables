use super::*;

#[test]
fn polish_mac_panels_agents_fit_their_contents_and_scroll_with_done_visible() {
    let mut w = Window::open();
    let active = w.rt.state.project().active;
    w.agent(
        "write_cells",
        json!({"table":"Revenue","start":"B2","rows":[[7]]}),
    )
    .unwrap();
    w.script_menu("agents");
    let (r, _) = w.rt.presented("agents-dialog").unwrap();
    let (done, _) = w.rt.presented("agents-done").unwrap();
    assert!(r[3] < 440.0 && done[0] > r[0] + r[2] / 2.0);
    assert!(!w.rt.accessibility_json().to_string().contains("(Selected)"));
    assert!(w.rt.accessibility_json().to_string().contains("radio"));
    w.rt.update(|s, _| s.agents.changes = vec![s.agents.changes[0].clone(); 50]);
    w.rt.frame(FRAME);
    w.rt.update(|_, tx| tx.scroll_key_to("agents-change-49", 0.0));
    w.rt.frame(FRAME);
    let all = w.rt.elements();
    for key in ["agents-change-49", "agents-done"] {
        assert!(
            all.iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap()
                .visible[3]
                > 0.0
        );
    }
    w.press(Key::Enter);
    assert_eq!(
        w.rt.state.agents.access().unwrap(),
        super::agent_settings::Access::Change
    );
    assert!(!w.rt.state.agents.visible);
    assert_eq!(w.rt.state.project().active, active);
}
use crate::engine::Value;
use crate::engine::pattern::Pattern;
use serde_json::{Value as Json, json};

fn schema_accepts(schema: &Json, value: &Json) -> bool {
    if let Some(choices) = schema["anyOf"].as_array() {
        return choices.iter().any(|s| schema_accepts(s, value));
    }
    let kind = |s: &str| match s {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
        _ => false,
    };
    if schema["type"].as_str().is_some_and(|s| !kind(s))
        || schema["type"]
            .as_array()
            .is_some_and(|a| !a.iter().any(|s| kind(s.as_str().unwrap())))
        || schema["enum"]
            .as_array()
            .is_some_and(|a| !a.contains(value))
    {
        return false;
    }
    if let Some(obj) = value.as_object() {
        if schema["required"]
            .as_array()
            .is_some_and(|r| r.iter().any(|key| !obj.contains_key(key.as_str().unwrap())))
        {
            return false;
        }
        for (key, value) in obj {
            let property = schema["properties"]
                .get(key)
                .unwrap_or(&schema["additionalProperties"]);
            if property.is_object() && !schema_accepts(property, value) {
                return false;
            }
        }
    }
    if let Some(items) = value.as_array() {
        if schema["minItems"]
            .as_u64()
            .is_some_and(|n| items.len() < n as usize)
            || schema["maxItems"]
                .as_u64()
                .is_some_and(|n| items.len() > n as usize)
        {
            return false;
        }
        if schema["items"].is_object() && items.iter().any(|v| !schema_accepts(&schema["items"], v))
        {
            return false;
        }
    }
    true
}

/// Assistants refuse replies that differ from what a tool says it gives.
pub(super) fn as_described(w: &Window, tool: &str, reply: &Json) -> bool {
    let tools = agent::tools_for(&w.rt.state.agents);
    let tool = tools.iter().find(|t| t["name"] == tool).unwrap();
    schema_accepts(&tool["outputSchema"], reply)
}

#[test]
fn mcp_mc11_name_based_table_renames_are_not_advertised_as_idempotent() {
    let mut w = Window::open();
    let original = w.rt.state.project().id;
    let tools = agent::tools_for(&w.rt.state.agents);
    let tool = tools.iter().find(|t| t["name"] == "format_table").unwrap();
    assert_eq!(tool["annotations"]["idempotentHint"], false);
    w.agent(
        "duplicate_canvas",
        json!({"canvas":original,"name":"February"}),
    )
    .unwrap();
    let args = json!({"table":"Revenue","name":"Net sales"});
    w.agent("format_table", args.clone()).unwrap();
    assert_eq!(w.rt.state.projects[0].tables[0].name, "Revenue");
    w.agent("format_table", args).unwrap();
    assert_eq!(w.rt.state.projects[0].tables[0].name, "Net sales");
    assert_eq!(w.rt.state.projects[1].tables[0].name, "Net sales");
}

#[test]
fn mcp_mc11_clearing_text_titles_and_formatting_has_destructive_hints() {
    let mut w = Window::open();
    let tools = agent::tools_for(&w.rt.state.agents);
    for name in [
        "change_text",
        "change_chart",
        "format_cells",
        "format_table",
        "rename_canvas",
    ] {
        assert_eq!(
            tools.iter().find(|t| t["name"] == name).unwrap()["annotations"]["destructiveHint"],
            true,
            "{name}"
        );
    }
    let text = w.agent("create_text", json!({"text":"Heading"})).unwrap();
    w.agent("change_text", json!({"text_box":text["id"],"text":""}))
        .unwrap();
    assert_eq!(
        w.rt.state.project().charts[0]
            .title
            .as_deref()
            .unwrap_or_default(),
        ""
    );
    let chart = w
        .agent("create_chart", json!({"table":"Revenue","title":"Sales"}))
        .unwrap();
    w.agent("change_chart", json!({"chart":chart["id"],"title":""}))
        .unwrap();
    assert!(w.rt.state.project().charts[1].title.is_none());
    w.agent(
        "format_cells",
        json!({"table":"Revenue","range":"A2","bold":true,"color":"Red"}),
    )
    .unwrap();
    w.agent(
        "format_cells",
        json!({"table":"Revenue","range":"A2","clear":true}),
    )
    .unwrap();
    let style = w.rt.state.project().tables[0].sheet.style(Pos::new(0, 1));
    assert!(!style.bold && style.color.is_none());
}

#[test]
fn mcp_mc11_reading_schemas_match_real_replies_without_changing_legacy_text_or_styles() {
    let mut w = Window::open();
    w.agent("create_table", json!({"name":"Empty"})).unwrap();
    for (tool, args) in [
        (
            "create_plot",
            json!({"functions":["x"], "y_range":[0, null]}),
        ),
        ("create_chart", json!({"table":"Revenue"})),
        ("create_text", json!({"text":"Heading"})),
    ] {
        w.agent(tool, args).unwrap();
    }
    #[cfg(target_os = "macos")]
    w.saved_script("print('hello');");
    let tools = agent::tools_for(&w.rt.state.agents);
    let mut calls = vec![
        ("list_canvases", json!({})),
        ("read_table", json!({"table":"Revenue","styles":true})),
        ("read_table", json!({"table":"Empty","styles":true})),
        ("read_table", json!({"table":"Revenue","plain":true})),
        ("summarize_table", json!({"table":"Revenue","by":["A"]})),
        (
            "evaluate_function",
            json!({"function":"sqrt(x)","x":[-1,4]}),
        ),
        (
            "check_formula",
            json!({"table":"Revenue","cell":"D2","formula":"=1/0"}),
        ),
        ("find_cells", json!({"table":"Revenue","query":"Online"})),
        ("describe_functions", json!({"name":"SUM"})),
    ];
    #[cfg(target_os = "macos")]
    calls.extend([
        ("list_scripts", json!({})),
        ("read_script_output", json!({})),
    ]);
    for (name, args) in calls {
        let raw = w.agent(name, args).unwrap();
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        assert!(tool["outputSchema"].is_object(), "{name}");
        let reply = crate::mcp::tool_result(tool, Ok(raw.clone()), false);
        assert!(
            schema_accepts(&tool["outputSchema"], &reply["structuredContent"]),
            "{name}"
        );
        assert_eq!(
            reply["content"][0]["text"].as_str().unwrap(),
            raw.to_string()
        );
        assert_eq!(reply["structuredContent"], raw);
    }
}

#[test]
#[cfg(target_os = "macos")]
fn mcp_mc11_picture_metadata_and_errors_keep_original_content_blocks() {
    let mut w = Window::open();
    let tools = agent::tools_for(&w.rt.state.agents);
    let image = tools.iter().find(|t| t["name"] == "show_canvas").unwrap();
    let raw = w
        .agent(
            "show_canvas",
            json!({"table":"Revenue","width":600,"height":400}),
        )
        .unwrap();
    let reply = crate::mcp::tool_result(image, Ok(raw), true);
    assert_eq!(reply["content"][0]["type"], "image");
    assert_eq!(reply["content"][0]["mimeType"], "image/png");
    assert!(reply["content"][0]["data"].is_string());
    assert!(reply["structuredContent"].get("data").is_none());
    assert!(schema_accepts(
        &image["outputSchema"],
        &reply["structuredContent"]
    ));
    assert_eq!(
        serde_json::from_str::<Json>(reply["content"][1]["text"].as_str().unwrap()).unwrap(),
        reply["structuredContent"]
    );
    let reader = tools.iter().find(|t| t["name"] == "read_table").unwrap();
    let error = crate::mcp::tool_result(reader, Err("Not found.".into()), false);
    assert_eq!(error["isError"], true);
    assert_eq!(error["content"][0]["text"], "Not found.");
    assert!(error.get("structuredContent").is_none());
    let classic = crate::mcp::tool("read_table", "Classic", true, &[], json!({}));
    let old = crate::mcp::tool_result(&classic, Ok(json!({"name":"Classic"})), false);
    assert!(old.get("structuredContent").is_none());
    assert_eq!(old["content"][0]["text"], r#"{"name":"Classic"}"#);
}

#[test]
fn mcp_mc11_annotations_describe_actual_navigation_repeated_creation_and_deletion() {
    let mut w = Window::open();
    let tools = agent::tools_for(&w.rt.state.agents);
    let tool = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap();
    for t in &tools {
        assert!(
            t["annotations"]["title"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        for key in ["readOnlyHint", "destructiveHint", "idempotentHint"] {
            assert!(t["annotations"][key].is_boolean());
        }
    }
    assert_eq!(tool("read_table")["annotations"]["readOnlyHint"], true);
    assert_eq!(tool("create_text")["annotations"]["idempotentHint"], false);
    assert_eq!(tool("create_text")["annotations"]["destructiveHint"], false);
    for _ in 0..2 {
        w.agent("create_text", json!({"text":"Heading"})).unwrap();
    }
    assert_eq!(w.rt.state.project().charts.len(), 2);
    assert_eq!(tool("edit_rows")["annotations"]["destructiveHint"], true);
    assert_eq!(tool("edit_rows")["annotations"]["idempotentHint"], false);
    let rows = w.rt.state.project().tables[0].rows;
    for _ in 0..2 {
        w.agent(
            "edit_rows",
            json!({"table":"Revenue","range":"3:3","action":"delete"}),
        )
        .unwrap();
    }
    assert_eq!(w.rt.state.project().tables[0].rows, rows - 2);
    assert_eq!(tool("format_cells")["annotations"]["idempotentHint"], true);
    let args = json!({"table":"Revenue","range":"B2","bold":true});
    w.agent("format_cells", args.clone()).unwrap();
    let before = w.rt.state.project().tables[0].clone();
    assert!(w.agent("format_cells", args).is_err());
    assert!(w.rt.state.project().tables[0].same(&before));
    let id = w.rt.state.project().id;
    w.agent("create_canvas", json!({"name":"Other"})).unwrap();
    assert_eq!(tool("open_canvas")["annotations"]["readOnlyHint"], false);
    assert_eq!(tool("open_canvas")["annotations"]["idempotentHint"], true);
    for _ in 0..2 {
        w.agent("open_canvas", json!({"canvas":id})).unwrap();
    }
    assert_eq!(w.rt.state.project().id, id);
}

#[test]
#[cfg(target_os = "macos")]
fn mcp_mc11_consuming_script_output_is_not_advertised_or_permitted_as_read_only() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let run = w.agent("run_script_source", json!({"source":"print('first'); for (let i=0;i<1000;i++) print('next');","name":"Stream","stream":true})).unwrap();
    let id = &run["script"];
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let out = w
            .agent("read_script_output", json!({"script":id,"consume":true}))
            .unwrap();
        if out["chunk"].as_str().unwrap().contains("first") {
            break;
        }
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let next = w
        .agent("read_script_output", json!({"script":id,"consume":true}))
        .unwrap();
    assert!(!next["chunk"].as_str().unwrap().contains("first"));
    let settings = file.path().with_file_name("agents.json");
    w.rt.state.agents.path = Some(settings.clone());
    std::fs::write(&settings, r#"{"access":"Read Only"}"#).unwrap();
    assert!(
        !agent::tools_for(&w.rt.state.agents)
            .iter()
            .any(|t| t["name"] == "read_script_output")
    );
    assert!(
        w.agent("read_script_output", json!({"script":id,"consume":true}))
            .is_err()
    );
    std::fs::write(&settings, r#"{"access":"Read and Change"}"#).unwrap();
    w.agent("stop_script", json!({"script":id})).unwrap();
    w.finish_script();
}

#[test]
#[cfg(target_os = "macos")]
fn plot_tools_scripts_create_plots_validate_ranges_and_read_current_objects() {
    let mut w = Window::open();
    let script = w.saved_script(r#"
        const c = canvas;
        let refused = false;
        try { c.addPlot(["sin(x)"], {yRange: [NaN, 2]}); } catch (e) { refused = true; }
        if (!refused) throw new Error("A nonfinite limit must be refused.");
        const accepted = [];
        for (const y of [[0, Number("N/A")], [0, Infinity], [0, undefined], [0, new Date(NaN)], [0, ,]]) {
            for (const batch of [false, true]) {
                let refused = false;
                try {
                    const request = {functions: ["x"], y_range: y};
                    if (batch) tool("edit", {calls: [
                        {tool: "create_plot", arguments: {functions: ["x"]}},
                        {tool: "create_plot", arguments: request}
                    ]});
                    else tool("create_plot", request);
                } catch (e) { refused = true; }
                if (!refused) accepted.push(batch ? "batch" : "direct");
            }
        }
        if (accepted.length) throw new Error("Invalid plots accepted: " + accepted.join(", "));
        const p = c.addPlot(["sin(x)", "cos(x)"], {xRange: [-5, 5], yRange: [-2, 2], title: "Waves"});
        const found = c.objects.find(o => o.id === p.id);
        if (!found || found.functions.length !== 2 || c.charts[0] !== "Waves")
            throw new Error("Current objects and the existing title list must agree.");
        print(p.title);
        const automatic = tool("create_plot", {functions: ["x"], y_range: [0, null], title: "Automatic"});
        if (automatic.y_range[1] !== null || c.objects.length !== 2)
            throw new Error("An explicit null end must stay automatic.");
    "#);
    w.agent("run_script", json!({"script":script})).unwrap();
    w.finish_script();
    assert!(!w.rt.state.scripts.choice);
    assert_eq!(w.rt.state.project().charts.len(), 2);
    let info = w.agent("list_canvases", json!({})).unwrap();
    assert_eq!(
        info["canvases"][0]["objects"][0]["functions"],
        json!(["sin(x)", "cos(x)"])
    );
    assert_eq!(
        info["canvases"][0]["objects"][0]["x_range"],
        json!([-5.0, 5.0])
    );
    w.shortcut('z');
    assert!(w.rt.state.project().charts.is_empty());
}

#[test]
fn plot_tools_create_inspect_draw_undo_and_reopen_without_changing_the_view() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    let p = w.rt.state.project();
    let before = (
        p.active,
        p.selected.clone(),
        p.chart,
        p.pan.get(),
        p.zoom,
        w.rt.state.inspector,
    );
    let plot = w.agent("create_plot", json!({
        "functions":["sin(x)", "cos(x)"], "x_range":[0, 6], "y_range":[-2, null], "title":"Waves"
    })).unwrap();
    assert_eq!(plot["functions"], json!(["sin(x)", "cos(x)"]));
    assert_eq!(plot["x_range"], json!([0.0, 6.0]));
    assert_eq!(plot["y_range"], json!([-2.0, null]));
    assert_eq!(plot["title"], "Waves");
    let p = w.rt.state.project();
    assert_eq!(
        (
            p.active,
            p.selected.clone(),
            p.chart,
            p.pan.get(),
            p.zoom,
            w.rt.state.inspector
        ),
        before
    );
    let listed = w.agent("list_canvases", json!({})).unwrap();
    assert_eq!(listed["canvases"][0]["objects"][0]["id"], plot["id"]);
    assert_eq!(
        listed["canvases"][0]["objects"][0]["y_range"],
        plot["y_range"]
    );
    w.act("fit");
    assert!(w.rt.find("chart-0-curves").is_some());
    w.shortcut('z');
    assert!(w.rt.state.project().charts.is_empty());
    w.act("redo");
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    let listed = w.agent("list_canvases", json!({})).unwrap();
    assert_eq!(listed["canvases"][0]["objects"][0], plot);
}

#[test]
fn plot_tools_invalid_requests_are_atomic_and_other_canvases_keep_typing() {
    let mut w = Window::open();
    let before = w.agent("list_canvases", json!({})).unwrap();
    let cases = json!([
        {"functions":[]}, {"functions":["sin("]}, {"functions":[1]},
        {"functions":["x"],"x_range":[2,1]}, {"functions":["x"],"x_range":[1,1]},
        {"functions":["x"],"x_range":[0,1e101]}, {"functions":["x"],"x_range":null},
        {"functions":["x"],"y_range":[null,1e101]}, {"functions":["x"],"y_range":[2,1]},
        {"functions":["x"],"y_range":["automatic",null]}, {"functions":["x"],"table":"Revenue"},
        {"functions":["x"],"title":null}, {"functions":["x"],"canvas":"Missing"}
    ]);
    for args in cases.as_array().unwrap() {
        assert!(w.agent("create_plot", args.clone()).is_err(), "{args}");
        assert_eq!(w.agent("list_canvases", json!({})).unwrap(), before);
    }
    assert!(
        w.agent("create_plot", json!({"functions":vec!["x"; 7]}))
            .is_err()
    );
    let old = w.rt.state.project().id;
    w.agent("create_canvas", json!({"name":"Draft work"}))
        .unwrap();
    w.rt.click("table-0-B2");
    w.keys("Draft");
    assert!(w.agent("create_plot", json!({"functions":["x"]})).is_err());
    w.agent(
        "create_plot",
        json!({"canvas":old,"functions":["x"],"y_range":[null,3]}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().name, "Draft work");
    assert!(w.rt.state.editing.is_some());
    w.keys("\n");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(1, 1)),
        "Draft"
    );
}

#[test]
fn plot_tools_batches_are_atomic_ordered_and_one_undo() {
    let mut w = Window::open();
    let before = w.agent("list_canvases", json!({})).unwrap();
    assert!(
        w.agent(
            "edit",
            json!({"calls":[
                {"tool":"create_plot","arguments":{"functions":["sin(x)"]}},
                {"tool":"create_plot","arguments":{"functions":[]}}
            ]})
        )
        .is_err()
    );
    assert_eq!(w.agent("list_canvases", json!({})).unwrap(), before);
    w.agent(
        "edit",
        json!({"calls":[
            {"tool":"create_plot","arguments":{"functions":["sin(x)"]}},
            {"tool":"create_plot","arguments":{"functions":["cos(x)"],"title":"Cosine"}}
        ]}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().charts.len(), 2);
    let p = w.rt.state.project();
    assert!(p.charts.iter().all(|c| {
        p.stacking
            .contains(&crate::canvas::layers::Layer::Chart(c.id))
    }));
    let bytes = super::persistence::document::write(w.rt.state.project()).unwrap();
    let reopened = super::persistence::document::read(&bytes).unwrap();
    assert_eq!(reopened.charts.len(), 2);
    w.act("fit");
    assert!(w.rt.find("chart-0-curves").is_some() && w.rt.find("chart-1-curves").is_some());
    w.shortcut('z');
    assert!(w.rt.state.project().charts.is_empty());
}

#[test]
#[cfg(target_os = "macos")]
fn mcp_mc12_inactive_chart_pictures_wait_for_a_different_canvas_data_preview() {
    let mut w = Window::open();
    let january = w
        .agent(
            "create_chart",
            json!({"table":"Revenue","range":"A1:B5","title":"Sales"}),
        )
        .unwrap();
    w.rt.state.project_mut().chart = Some(0);
    w.agent("create_canvas", json!({"name":"February"}))
        .unwrap();
    let table = w.rt.state.project().tables[0].id;
    w.agent(
        "write_cells",
        json!({"table":table,"start":"A1","rows":[["Channel","Sales","Costs"],["Online",7,4]]}),
    )
    .unwrap();
    w.agent(
        "create_chart",
        json!({"table":table,"range":"A1:C2","title":"Costs"}),
    )
    .unwrap();
    w.rt.update(|s, tx| {
        s.project_mut().chart = Some(0);
        s.edit_chart(tx);
    });
    let draft = w.rt.state.chart_data;
    assert!(draft.is_some());
    assert!(
        w.agent(
            "show_canvas",
            json!({"chart":january["id"],"width":600,"height":400})
        )
        .is_err()
    );
    assert_eq!(w.rt.state.chart_data, draft);
    w.rt.state.chart_data = None;
    let out = w
        .agent(
            "show_canvas",
            json!({"chart":january["id"],"width":600,"height":400}),
        )
        .unwrap();
    assert_eq!(out["id"], january["id"]);
    assert_eq!(w.rt.state.project().name, "February");
}

#[test]
#[cfg(target_os = "macos")]
fn mcp_mc12_renderer_rejection_returns_a_text_error_without_panicking() {
    let gpu = rune::render::Gpu::try_new(rune::render::Gpu::instance(), None).unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::agent_picture::make_renderer(&gpu, rune::wgpu::TextureFormat::Depth32Float)
    }));
    assert!(result.is_ok(), "Renderer rejection must return an error.");
    let native = crate::mcp::image_result(result.unwrap().map(|_| json!({})));
    assert_eq!(native["isError"], true);
    assert_eq!(native["content"][0]["type"], "text");
}

#[test]
#[cfg(target_os = "macos")]
fn mcp_mc12_table_images_show_real_cell_changes_and_keep_camera_and_redo() {
    use base64::Engine;
    let mut w = Window::open();
    let table = w.rt.state.project().tables[0].id;
    w.rt.click("table-0-B2");
    w.rt.state.project_mut().zoom = 2.0;
    w.rt.state.project().pan.set([-100.0, -80.0]);
    let active = w.rt.state.project().active;
    let view = (w.rt.state.project().zoom, w.rt.state.project().pan.get());
    let args = json!({"table":table,"width":640,"height":400});
    let before = w.agent("show_canvas", args.clone()).unwrap();
    let png = base64::engine::general_purpose::STANDARD
        .decode(before["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 640);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 400);
    assert!(png.len() > 1000);
    assert_eq!(w.rt.state.project().active, active);
    assert_eq!(
        (w.rt.state.project().zoom, w.rt.state.project().pan.get()),
        view
    );
    w.agent(
        "write_cells",
        json!({"table":table,"start":"B2","rows":[[12345]]}),
    )
    .unwrap();
    let after = w.agent("show_canvas", args.clone()).unwrap();
    assert!(before["data"] != after["data"]);
    w.shortcut('z');
    w.agent("show_canvas", args).unwrap();
    w.rt.update(|s, tx| s.act("redo", tx));
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "12345");
    let native = crate::mcp::image_result(Ok(after));
    assert_eq!(native["content"][0]["type"], "image");
    assert_eq!(native["content"][0]["mimeType"], "image/png");
    assert!(
        !native["content"][1]["text"]
            .as_str()
            .unwrap()
            .contains("\"data\"")
    );
}

#[test]
#[cfg(target_os = "macos")]
fn mcp_mc12_canvas_and_inactive_chart_images_keep_identity_and_saved_content() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let original = w.rt.state.project().id;
    let other = w
        .agent("create_canvas", json!({"name":"Forecast"}))
        .unwrap();
    let table = w.rt.state.project().tables[0].id;
    w.agent(
        "write_cells",
        json!({"table":table,"start":"A1","rows":[["Year","Sales"],["2026",7]]}),
    )
    .unwrap();
    let chart = w
        .agent(
            "create_chart",
            json!({"table":table,"range":"A1:B2","title":"Forecast"}),
        )
        .unwrap();
    w.agent("open_canvas", json!({"canvas":original})).unwrap();
    let settings = file.path().with_file_name("picture-access.json");
    std::fs::write(&settings, r#"{"access":"Read Only"}"#).unwrap();
    w.rt.state.agents.path = Some(settings);
    let out = w
        .agent(
            "show_canvas",
            json!({"chart":chart["id"],"width":600,"height":400}),
        )
        .unwrap();
    assert_eq!(out["id"], chart["id"]);
    let whole = w
        .agent(
            "show_canvas",
            json!({"canvas":other["id"],"width":600,"height":400}),
        )
        .unwrap();
    assert_eq!(whole["id"], other["id"]);
    assert!(whole["data"] != out["data"]);
    assert_eq!(w.rt.state.project().id, original);
    w.wait_save();
    drop(w);
    assert_eq!(file.open().rt.state.project().id, original);
}

#[test]
#[cfg(target_os = "macos")]
fn mcp_mc12_bad_selectors_dimensions_and_busy_calls_do_not_change_anything() {
    let mut w = Window::open();
    let before = w.agent("list_canvases", json!({})).unwrap();
    for args in [
        json!({"canvas":"missing"}),
        json!({"table":"missing"}),
        json!({"chart":"missing"}),
        json!({"canvas":"Sales overview","table":"Revenue"}),
        json!({"width":1}),
        json!({"height":1201}),
        json!({"width":2.5}),
        json!({"table":null}),
    ] {
        assert!(w.agent("show_canvas", args).is_err());
        assert_eq!(w.agent("list_canvases", json!({})).unwrap(), before);
    }
    let text = w.agent("create_text", json!({"text":"Heading"})).unwrap();
    assert!(
        w.agent("show_canvas", json!({"chart":text["id"]}))
            .unwrap_err()
            .contains("text box")
    );
    w.rt.state.pressing = true;
    assert!(w.agent("show_canvas", json!({})).is_err());
    w.rt.state.pressing = false;
    w.rt.click("table-0-rename");
    w.keys("Draft");
    assert!(w.agent("show_canvas", json!({})).is_err());
    assert_eq!(w.rt.state.title.text, "Draft");
    assert!(crate::mcp::image_result(Err("No picture.".into()))["isError"] == true);
}

fn tb6b_rows(w: &Window, i: usize) -> Vec<u32> {
    w.rt.state.project().tables[i].visible_rows().collect()
}

#[test]
fn tb6b_population_summary_filters_are_refused_instead_of_silently_empty() {
    let mut w = Window::open();
    let args = json!({"table": "Revenue", "values": [{"column": "Sales", "how": "sum"}], "plain": true,
        "filter": {"Sales": {"Rule": ["Top", ["2"]]}}});
    let error = w.agent("summarize_table", args).unwrap_err();
    assert!(!error.contains("filter_table"));
}

#[test]
fn tb6b_review_ranks_include_generated_formula_results() {
    let mut w = Window::open();
    let rows = json!([["Sales", "Sorted"], [10, "=SORT(A2:A4)"], [20], [30]]);
    w.agent("create_table", json!({"name": "Spilled", "rows": rows}))
        .unwrap();
    let args =
        json!({"table": "Spilled", "filters": [{"column": "B", "test": "Top", "values": ["1"]}]});
    w.agent("filter_table", args).unwrap();
    assert_eq!(tb6b_rows(&w, 2), vec![0, 3]);
}

#[test]
fn tb6b_agent_ranks_keep_ties_skip_totals_and_validate_counts() {
    let mut w = Window::open();
    let rows = json!([
        ["Item", "Amount"],
        ["a", 10],
        ["b", 20],
        ["c", 20],
        ["d", 30],
        ["Total", "=SUM(B2:B5)"]
    ]);
    w.agent("create_table", json!({"name": "Amounts", "rows": rows}))
        .unwrap();
    for (test, values, seen) in [
        ("Top", vec!["2"], vec![0, 2, 3, 4, 5]),
        ("Bottom", vec!["2"], vec![0, 1, 2, 3, 5]),
    ] {
        let args = json!({"table": "Amounts", "filters": [{"column": "B", "test": test, "values": values}]});
        w.agent("filter_table", args).unwrap();
        assert_eq!(tb6b_rows(&w, 2), seen);
    }
    let before = w.rt.state.project().tables[2].clone();
    for value in ["0", "-1", "1.5", "200001"] {
        let args = json!({"table": "Amounts", "filters": [{"column": "B", "test": "Top", "values": [value]}]});
        assert!(w.agent("filter_table", args).is_err());
        assert!(before.same(&w.rt.state.project().tables[2]));
    }
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[2].hidden_rows.insert(4);
        p.refresh();
    });
    let args =
        json!({"table": "Amounts", "filters": [{"column": "B", "test": "Top", "values": ["1"]}]});
    w.agent("filter_table", args).unwrap();
    assert_eq!(tb6b_rows(&w, 2), vec![0, 2, 3, 5]);
    let before = w.rt.state.project().tables[2].filter.clone();
    w.rt.update(|s, tx| {
        s.project_mut().active = (2, B2);
        let menu = s
            .project()
            .filter_menu(rune::PopupMenu::new(), commands::Target::Column(1));
        assert!(menu.find("filter:1:1").is_none());
        s.command("filter:1:1", tx);
    });
    assert_eq!(w.rt.state.project().tables[2].filter, before);
    let rows = json!([["Amount"], ["=0.1+0.2"], [0.3], [0.1]]);
    w.agent("create_table", json!({"name": "Decimals", "rows": rows}))
        .unwrap();
    let args =
        json!({"table": "Decimals", "filters": [{"column": "A", "test": "Top", "values": ["1"]}]});
    w.agent("filter_table", args).unwrap();
    assert_eq!(tb6b_rows(&w, 3), vec![0, 1, 2]);
}

fn connections_window(file: &super::persistence_tests::Workspace) -> (Window, std::path::PathBuf) {
    let home = file.path().with_file_name("assistant-home");
    let apps = home.join("Applications");
    std::fs::create_dir_all(apps.join("Claude.app/Contents")).unwrap();
    std::fs::write(
        apps.join("Claude.app/Contents/Info.plist"),
        "com.anthropic.claudefordesktop",
    )
    .unwrap();
    std::fs::create_dir_all(home.join("Library/Application Support/Claude")).unwrap();
    std::fs::create_dir_all(home.join(".codex")).unwrap();
    let mut rt = build()
        .with_state(Canvas::open(file.path()).unwrap())
        .headless_runtime((740.0, 440.0), Env::new(false, 2.0));
    rt.use_clipboard(&rune::clipboard::memory());
    rt.frame(FRAME);
    let mut w = Window { rt };
    w.rt.state.connections = Some(super::agent_connections::Connections::new(
        home.clone(),
        vec![apps],
        "/Applications/Tables Canvas.app/Contents/MacOS/Tables".into(),
    ));
    w.rt.frame(FRAME);
    (w, home)
}

#[test]
fn mcp_mc8_connects_claude_with_backups_and_preserves_classic_and_redo() {
    use std::os::unix::fs::PermissionsExt;
    let file = super::persistence_tests::Workspace::new();
    let (mut w, home) = connections_window(&file);
    let path = home.join("Library/Application Support/Claude/claude_desktop_config.json");
    let original = r#"{"mcpServers":{"tables-local":{"command":"Tables","args":["mcp"]},"other":{"command":"node","env":{"TOKEN":"private"}}},"zoom":1.25}"#;
    std::fs::write(&path, original).unwrap();
    w.agent(
        "write_cells",
        json!({"table":"Revenue","start":"B2","rows":[[7]]}),
    )
    .unwrap();
    w.shortcut('z');
    w.script_menu("agents");
    w.rt.update(|_, tx| tx.focus("agents-connect-claude", true));
    w.press(Key::Enter);
    let saved: Json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        saved["mcpServers"]["tables-canvas"]["args"],
        json!(["--canvas", "mcp"])
    );
    assert_eq!(saved["mcpServers"]["other"]["env"]["TOKEN"], "private");
    assert_eq!(saved["mcpServers"]["tables-local"]["args"], json!(["mcp"]));
    let backups: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|p| p.file_name().to_string_lossy().contains("tables-backup"))
        .collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(
        std::fs::read_to_string(backups[0].path()).unwrap(),
        original
    );
    assert_eq!(
        std::fs::metadata(backups[0].path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    w.rt.click("agents-connect-claude");
    let back: Json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(back, serde_json::from_str::<Json>(original).unwrap());
    w.press(Key::Escape);
    w.rt.update(|s, tx| s.act("redo", tx));
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "7");
}

#[test]
fn mcp_mc8_codex_preserves_comments_and_stale_disconnect_never_removes_another_server() {
    let file = super::persistence_tests::Workspace::new();
    let (mut w, home) = connections_window(&file);
    let path = home.join(".codex/config.toml");
    std::fs::write(
        &path,
        "# Mine\nmodel = 'o'\n[mcp_servers.tables-local]\ncommand = 'Tables'\nargs = ['mcp']\n",
    )
    .unwrap();
    w.script_menu("agents");
    w.rt.click("agents-connect-codex");
    let on = std::fs::read_to_string(&path).unwrap();
    assert!(
        on.contains("# Mine")
            && on.contains("[mcp_servers.tables-local]")
            && on.contains("--canvas")
    );
    let changed = format!("{on}\n[mcp_servers.tables-canvas.env]\nKEEP = 'private'\n");
    std::fs::write(&path, &changed).unwrap();
    w.rt.click("agents-connect-codex");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), changed);
    w.press(Key::Escape);
    w.script_menu("agents");
    w.press(Key::Escape);
    let foreign = "[mcp_servers.tables-canvas]\ncommand = '/bin/echo'\nargs = ['private']\n";
    std::fs::write(&path, foreign).unwrap();
    w.script_menu("agents");
    w.rt.click("agents-connect-codex");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), foreign);
    w.press(Key::Escape);
    w.script_menu("agents");
    w.rt.click("agents-connect-codex");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), foreign);
}

#[test]
fn mcp_mc8_unreadable_or_remote_configs_stay_untouched_and_copy_command_is_quoted() {
    let file = super::persistence_tests::Workspace::new();
    let (mut w, home) = connections_window(&file);
    let path = home.join("Library/Application Support/Claude/claude_desktop_config.json");
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    let active = w.rt.state.project().active;
    for raw in [
        "not json",
        r#"{"mcpServers":{"tables-canvas":{"url":"https://example.invalid/mcp"}}}"#,
        r#"{"mcpServers":{"tables-canvas":{"command":["node","server.js"]}}}"#,
        r#"{"mcpServers":{"tables-canvas":{"command":"Tables","args":3}}}"#,
    ] {
        std::fs::write(&path, raw).unwrap();
        w.script_menu("agents");
        w.rt.click("agents-connect-claude");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
        w.rt.click("agents-copy-command");
        assert_eq!(
            clipboard.text().unwrap().as_str(),
            "'/Applications/Tables Canvas.app/Contents/MacOS/Tables' --canvas mcp"
        );
        w.press(Key::Escape);
        assert_eq!(w.rt.state.project().active, active);
    }
    assert_eq!(
        std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|p| p.file_name().to_string_lossy().contains("tables-backup"))
            .count(),
        0
    );
}

#[test]
fn mcp_mc8_malformed_codex_server_fields_are_rejected_before_backup() {
    let file = super::persistence_tests::Workspace::new();
    let (mut w, home) = connections_window(&file);
    let path = home.join(".codex/config.toml");
    let raw = "[mcp_servers.tables-canvas]\ncommand = ['node', 'server.js']\n";
    std::fs::write(&path, raw).unwrap();
    w.script_menu("agents");
    w.rt.click("agents-connect-codex");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
}

#[test]
fn mcp_mc8_dangling_settings_links_and_missing_codex_files_are_never_replaced() {
    use std::os::unix::fs::symlink;
    let file = super::persistence_tests::Workspace::new();
    let (mut w, home) = connections_window(&file);
    let path = home.join("Library/Application Support/Claude/claude_desktop_config.json");
    symlink(home.join("unavailable.json"), &path).unwrap();
    w.script_menu("agents");
    w.rt.click("agents-connect-claude");
    assert!(
        std::fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(!home.join("unavailable.json").exists());
    w.press(Key::Escape);
    std::fs::create_dir_all(home.join("Applications/Codex.app/Contents")).unwrap();
    std::fs::write(
        home.join("Applications/Codex.app/Contents/Info.plist"),
        "com.openai.codex",
    )
    .unwrap();
    w.script_menu("agents");
    w.rt.click("agents-connect-codex");
    assert!(!home.join(".codex/config.toml").exists());
}

#[test]
#[cfg(target_os = "macos")]
fn mcp_mc7_agent_run_scripts_record_once_on_completion_with_the_initiating_client() {
    let mut w = Window::open();
    let id = w.saved_script("tool('write_cells', {table:'Revenue', start:'B2', rows:[[7]]});");
    w.caller("run_script", json!({"script":id}), "Claude Code")
        .unwrap();
    w.finish_script();
    assert_eq!(w.rt.state.agents.changes.len(), 1);
    assert_eq!(w.rt.state.agents.changes[0].client, "Claude Code");
    assert_eq!(
        w.rt.state.agents.changes[0].table,
        Some(w.rt.state.project().tables[0].id)
    );
    assert!(
        w.rt.state
            .menu_items()
            .iter()
            .any(|m| m.item_id() == "undo" && m.title().starts_with("Undo Script"))
    );
    assert!(
        !w.rt
            .state
            .menu_items()
            .iter()
            .any(|m| m.title().starts_with("Undo Changes by"))
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
}

#[test]
fn mcp_mc7_pivot_formatting_batches_keep_their_table_without_incidental_pivots() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.update(|s, tx| s.act("add-pivot", tx));
    let pivot = w.rt.state.project().tables.last().unwrap().id;
    w.rt.click("table-1-A2");
    w.agent(
        "edit",
        json!({"calls":[
            {"tool":"format_table","arguments":{"table":pivot,"color":"Teal"}},
            {"tool":"format_table","arguments":{"table":pivot,"widths":{"A":180}}}
        ]}),
    )
    .unwrap();
    assert_eq!(w.rt.state.agents.changes[0].table, Some(pivot));
    w.script_menu("agents");
    w.rt.click("agents-change-0");
    assert_eq!(
        w.rt.state.project().tables[w.rt.state.project().active.0].id,
        pivot
    );
    w.agent("edit", json!({"calls":[{"tool":"write_cells","arguments":{"table":"Revenue","start":"B2","rows":[[7]]}}]})).unwrap();
    assert_eq!(
        w.rt.state.agents.changes[0].table,
        Some(w.rt.state.project().tables[0].id)
    );
}

#[test]
fn mcp_mc7_runtime_headless_sessions_do_not_share_access_or_audit_files() {
    let mut first = Window::open();
    let mut second = Window::open();
    first.rt.state.agents = super::agent_settings::Settings::for_runtime(true);
    second.rt.state.agents = super::agent_settings::Settings::for_runtime(true);
    let one = first
        .rt
        .state
        .agents
        .path
        .clone()
        .expect("Headless settings must be isolated.");
    let two = second
        .rt
        .state
        .agents
        .path
        .clone()
        .expect("Headless settings must be isolated.");
    assert_ne!(one, two);
    first.rt.frame(FRAME);
    first.script_menu("agents");
    first.rt.click("agents-off");
    first.press(Key::Escape);
    assert_eq!(
        first.rt.state.agents.access().unwrap(),
        super::agent_settings::Access::Off
    );
    assert_eq!(
        second.rt.state.agents.access().unwrap(),
        super::agent_settings::Access::Change
    );
    second
        .agent(
            "write_cells",
            json!({"table":"Revenue","start":"B2","rows":[[7]]}),
        )
        .unwrap();
    assert!(two.with_extension("changes.json").exists());
    assert!(!one.with_extension("changes.json").exists());
}

#[test]
fn mcp_mc7_named_history_commands_never_commit_or_discard_a_draft() {
    let mut w = Window::open();
    w.agent(
        "write_cells",
        json!({"table":"Revenue","start":"B2","rows":[[7]]}),
    )
    .unwrap();
    for id in ["undo", "redo"] {
        if id == "redo" {
            w.shortcut('z');
        }
        let item =
            w.rt.state
                .menu_items()
                .into_iter()
                .find(|m| m.item_id() == id)
                .unwrap();
        w.rt.click("table-0-B2");
        w.keys("Tentative");
        let draft = w.rt.state.input.text.clone();
        assert!(
            !w.rt
                .state
                .menu_items()
                .iter()
                .find(|m| m.item_id() == id)
                .unwrap()
                .is_enabled()
        );
        w.rt.update(|s, tx| {
            assert!(item.invoke(s, tx));
        });
        assert!(w.rt.state.editing.is_some());
        assert_eq!(w.rt.state.input.text, draft);
        if id == "redo" {
            assert!(w.rt.state.history.can_redo());
        }
        w.press(Key::Escape);
    }
    w.script_menu("redo");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "7");
}

#[test]
fn mcp_mc7_chart_and_text_records_follow_their_owning_canvas() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.state.agents.path = Some(file.path().with_file_name("agents.json"));
    let original = w.rt.state.project().id;
    let other = w
        .agent("create_canvas", json!({"name":"Forecast"}))
        .unwrap();
    let source = w.rt.state.project().tables[0].id;
    w.agent(
        "write_cells",
        json!({"table":source,"start":"A1","rows":[["Item","Amount"],["Forecast",1]]}),
    )
    .unwrap();
    let chart = w
        .agent("create_chart", json!({"table":source,"title":"Old"}))
        .unwrap();
    let text = w.agent("create_text", json!({"text":"Old words"})).unwrap();
    w.agent("open_canvas", json!({"canvas":original})).unwrap();
    w.agent("change_chart", json!({"chart":chart["id"],"title":"New"}))
        .unwrap();
    assert_eq!(json!(w.rt.state.agents.changes[0].canvas), other["id"]);
    w.agent(
        "change_text",
        json!({"text_box":text["id"],"text":"New words"}),
    )
    .unwrap();
    assert_eq!(json!(w.rt.state.agents.changes[0].canvas), other["id"]);
    w.script_menu("agents");
    w.rt.click("agents-change-0");
    assert_eq!(json!(w.rt.state.project().id), other["id"]);
}

#[test]
fn mcp_mc7_recent_changes_keep_newest_records_and_drop_the_oldest() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let path = file
        .path()
        .with_file_name("agents.json")
        .with_extension("changes.json");
    w.rt.state.agents.path = Some(file.path().with_file_name("agents.json"));
    w.agent(
        "write_cells",
        json!({"table":"Revenue","start":"B2","rows":[[7]]}),
    )
    .unwrap();
    let saved: Json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let previous: Vec<_> = (0..50)
        .map(|i| {
            let mut change = saved[0].clone();
            change["client"] = json!(format!("Old {i}"));
            change
        })
        .collect();
    std::fs::write(&path, serde_json::to_vec(&previous).unwrap()).unwrap();
    w.agent(
        "write_cells",
        json!({"table":"Revenue","start":"B2","rows":[[9]]}),
    )
    .unwrap();
    let saved: Json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved.as_array().unwrap().len(), 50);
    assert_eq!(saved[0]["client"], "Claude");
    assert_eq!(saved[49]["client"], "Old 48");
}

#[test]
fn mcp_mc7_changes_persist_without_values_and_name_undo_and_redo() {
    let file = super::persistence_tests::Workspace::new();
    let path = file.path().with_file_name("agents.json");
    let mut w = file.open();
    w.rt.state.agents.path = Some(path.clone());
    let table = w.rt.state.project().tables[0].id;
    let secret = "Private amount, never in the audit";
    w.agent(
        "write_cells",
        json!({"table":table,"start":"B2","rows":[[secret]]}),
    )
    .unwrap();
    assert_eq!(w.rt.state.agents.changes[0].client, "Claude");
    assert_eq!(w.rt.state.agents.changes[0].table, Some(table));
    assert!(w.rt.state.agents.changes[0].time > 0);
    assert_eq!(
        w.rt.state
            .menu_items()
            .iter()
            .find(|m| m.item_id() == "undo")
            .unwrap()
            .title(),
        "Undo Changes by Claude"
    );
    w.script_menu("undo");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    assert_eq!(
        w.rt.state
            .menu_items()
            .iter()
            .find(|m| m.item_id() == "redo")
            .unwrap()
            .title(),
        "Redo Changes by Claude"
    );
    w.script_menu("redo");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), secret);
    w.agent(
        "write_cells",
        json!({"table":table,"start":"B2","rows":[[secret]]}),
    )
    .unwrap();
    w.agent("read_table", json!({"table":table})).unwrap();
    assert_eq!(w.rt.state.agents.changes.len(), 1);
    let raw = std::fs::read_to_string(path.with_extension("changes.json")).unwrap();
    assert!(!raw.contains(secret) && !raw.contains("rows") && !raw.contains("arguments"));
    drop(w);
    let mut reopened = file.open();
    reopened.rt.state.agents.path = Some(path);
    reopened.rt.frame(FRAME);
    reopened.script_menu("agents");
    assert_eq!(reopened.rt.state.agents.changes.len(), 1);
    assert!(reopened.rt.find("agents-change-0").is_some());
}

#[test]
fn mcp_mc7_batches_record_once_and_failures_never_record() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.state.agents.path = Some(file.path().with_file_name("agents.json"));
    let revenue = w.rt.state.project().tables[0].id;
    w.rt.click("table-1-A2");
    let first =
        json!({"tool":"write_cells","arguments":{"table":"Revenue","start":"B2","rows":[[7]]}});
    assert!(w.agent("edit", json!({"calls":[first, {"tool":"write_cells","arguments":{"table":"missing","start":"B2","rows":[[9]]}}]})).is_err());
    assert!(w.rt.state.agents.changes.is_empty());
    w.agent("edit", json!({"calls":[first, {"tool":"write_cells","arguments":{"table":"Revenue","start":"B3","rows":[[9]]}}]})).unwrap();
    assert_eq!(w.rt.state.agents.changes.len(), 1);
    assert_eq!(w.rt.state.agents.changes[0].table, Some(revenue));
    w.script_menu("agents");
    w.rt.click("agents-change-0");
    assert_eq!(
        w.rt.state.project().tables[w.rt.state.project().active.0].id,
        revenue
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(1, 2)),
        "$3200"
    );
    w.rt.update(|s, tx| s.act("redo", tx));
    assert_eq!(w.rt.state.agents.changes.len(), 1);
}

#[test]
fn mcp_mc7_audit_navigation_keeps_ids_after_table_removal_and_canvas_deletion() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.state.agents.path = Some(file.path().with_file_name("agents.json"));
    let original = w.rt.state.project().id;
    let other = w
        .agent("create_canvas", json!({"name":"Forecast"}))
        .unwrap();
    let table = w
        .agent("create_table", json!({"name":"Plan","rows":[[1]]}))
        .unwrap();
    w.agent(
        "write_cells",
        json!({"table":table["id"],"start":"A1","rows":[[7]]}),
    )
    .unwrap();
    w.rt.update(|s, tx| {
        s.project_mut().selected = vec![0];
        s.act("delete", tx);
    });
    assert_eq!(
        w.rt.state.project().tables[0].id.to_string(),
        table["id"].as_str().unwrap()
    );
    w.agent("open_canvas", json!({"canvas":original})).unwrap();
    w.script_menu("agents");
    w.rt.click("agents-change-0");
    assert!(!w.rt.state.agents.visible);
    assert_eq!(json!(w.rt.state.project().id), other["id"]);
    assert_eq!(
        w.rt.state.project().tables[w.rt.state.project().active.0]
            .id
            .to_string(),
        table["id"].as_str().unwrap()
    );
    w.agent("open_canvas", json!({"canvas":original})).unwrap();
    w.agent("delete_canvas", json!({"id":other["id"],"name":"Forecast"}))
        .unwrap();
    w.script_menu("agents");
    w.rt.click("agents-change-0");
    assert!(w.rt.state.agents.visible);
    assert_eq!(w.rt.state.project().id, original);
    assert!(
        w.rt.state
            .agents
            .audit_error
            .as_ref()
            .unwrap()
            .contains("Recently Deleted")
    );
}

#[test]
fn mcp_mc7_bad_audit_files_are_kept_and_data_changes_still_succeed() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let path = file.path().with_file_name("agents.json");
    w.rt.state.agents.path = Some(path.clone());
    std::fs::write(path.with_extension("changes.json"), "Unreadable audit").unwrap();
    w.agent(
        "write_cells",
        json!({"table":"Revenue","start":"B2","rows":[[7]]}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "7");
    assert_eq!(
        std::fs::read_to_string(path.with_extension("changes.json")).unwrap(),
        "Unreadable audit"
    );
    assert!(w.rt.state.agents.audit_error.is_some());
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
}

#[test]
fn tb6a_agents_use_calendar_week_month_year_and_last_days() {
    let _clock = rules::dates::Clock::at(crate::engine::date::serial(2024, 2, 29));
    let mut w = Window::open();
    let rows = json!([
        ["Due"],
        ["2024-02-01"],
        ["2024-02-29 23:59:59"],
        ["2024-03-01"],
        ["2024-02-25"],
        ["2024-02-24"],
        ["2024-01-01"],
        ["2023-12-31"]
    ]);
    w.agent("create_table", json!({"name": "Dates", "rows": rows}))
        .unwrap();
    for (test, values, seen) in [
        (rules::Test::Today, vec![], vec![0, 2]),
        (rules::Test::ThisWeek, vec![], vec![0, 2, 3, 4]),
        (rules::Test::ThisMonth, vec![], vec![0, 1, 2, 4, 5]),
        (rules::Test::ThisYear, vec![], vec![0, 1, 2, 3, 4, 5, 6]),
        (rules::Test::LastDays, vec!["5"], vec![0, 2, 4]),
    ] {
        let args =
            json!({"table": "Dates", "filters": [{"column": "A", "test": test, "values": values}]});
        w.agent("filter_table", args).unwrap();
        assert_eq!(
            w.rt.state.project().tables[2]
                .visible_rows()
                .collect::<Vec<_>>(),
            seen
        );
    }
    let before = w.rt.state.project().tables[2].clone();
    for value in ["0", "-1", "1.5", "$5", "36501"] {
        let args = json!({"table": "Dates", "filters": [{"column": "A", "test": "LastDays", "values": [value]}]});
        assert!(w.agent("filter_table", args).is_err());
        assert!(before.same(&w.rt.state.project().tables[2]));
    }
    let _next = rules::dates::Clock::at(crate::engine::date::serial(2024, 3, 1));
    w.rt.frame(65.0);
    w.shortcut('z');
    let keep = &w.rt.state.project().tables[2]
        .filter
        .as_ref()
        .unwrap()
        .columns()[0]
        .1;
    assert!(matches!(
        keep,
        filters::Keep::Rule(rules::Test::ThisYear, _)
    ));
}

#[test]
fn mcp_mc6_permissions_filter_tools_and_gate_the_real_call_path() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let path = file.path().with_file_name("agents.json");
    w.rt.state.agents.path = Some(path.clone());
    let original = w.rt.state.project().id;
    let other = w
        .agent("create_canvas", json!({"name": "December"}))
        .unwrap();
    let other_table = w.rt.state.project().tables[0].id;
    w.agent("open_canvas", json!({"canvas": original})).unwrap();
    assert!(
        agent::tools_for(&w.rt.state.agents)
            .iter()
            .any(|t| t["name"] == "write_cells")
    );
    w.rt.frame(FRAME);
    w.script_menu("agents");
    w.rt.click("agents-read");
    w.press(Key::Escape);
    let tools = agent::tools_for(&w.rt.state.agents);
    assert!(
        tools
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    assert!(tools.iter().any(|t| t["name"] == "read_table"));
    assert!(!tools.iter().any(|t| t["name"] == "open_canvas"));
    assert!(
        w.agent("open_canvas", json!({"canvas": other["id"]}))
            .unwrap_err()
            .contains("Read and Change")
    );
    w.agent("read_table", json!({"table": other_table}))
        .unwrap();
    assert_eq!(w.rt.state.project().id, original);
    assert!(w.agent("read_table", json!({"table": "Revenue"})).is_ok());
    let before = w.rt.state.project().tables[0].clone();
    assert!(
        w.agent(
            "write_cells",
            json!({"table":"Revenue","start":"B2","rows":[[7]]})
        )
        .unwrap_err()
        .contains("Read and Change")
    );
    let batch = json!({"calls": [{"tool": "write_cells", "arguments": {"table": "Revenue", "start": "B2", "rows": [[7]]}}]});
    assert!(
        w.agent("edit", batch)
            .unwrap_err()
            .contains("Read and Change")
    );
    assert!(w.rt.state.project().tables[0].same(&before));
    w.script_menu("agents");
    w.rt.click("agents-off");
    w.press(Key::Escape);
    assert!(agent::tools_for(&w.rt.state.agents).is_empty());
    assert!(
        w.agent("list_canvases", json!({}))
            .unwrap_err()
            .contains("off")
    );
    w.script_menu("agents");
    w.rt.click("agents-change");
    w.press(Key::Escape);
    w.agent(
        "write_cells",
        json!({"table":"Revenue","start":"B2","rows":[[7]]}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "7");
}

#[test]
fn mcp_mc6_keyboard_panel_preserves_unknown_settings_selection_and_redo() {
    let file = super::persistence_tests::Workspace::new();
    let path = file.path().with_file_name("agents.json");
    std::fs::write(&path, r#"{"future":{"keep":true}}"#).unwrap();
    let mut w = file.open();
    w.rt.state.agents.path = Some(path.clone());
    w.agent(
        "write_cells",
        json!({"table":"Revenue","start":"B2","rows":[[7]]}),
    )
    .unwrap();
    w.shortcut('z');
    let active = w.rt.state.project().active;
    w.script_menu("agents");
    w.press(Key::Tab);
    w.press(Key::Text(" ".into()));
    assert_eq!(
        w.rt.state.agents.access().unwrap(),
        super::agent_settings::Access::Read
    );
    let saved: Json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["future"]["keep"], true);
    assert_eq!(saved["access"], "Read Only");
    w.press(Key::Escape);
    assert!(!w.rt.state.agents.visible);
    assert_eq!(w.rt.state.project().active, active);
    w.rt.update(|s, tx| s.act("redo", tx));
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "7");
    drop(w);
    let mut reopened = file.open();
    reopened.rt.state.agents.path = Some(path);
    reopened.script_menu("agents");
    assert_eq!(
        reopened.rt.state.agents.access().unwrap(),
        super::agent_settings::Access::Read
    );
    assert!(
        agent::tools_for(&reopened.rt.state.agents)
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
}

#[test]
fn mcp_mc6_unreadable_settings_fail_closed_and_are_never_replaced() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let path = file.path().with_file_name("agents.json");
    w.rt.state.agents.path = Some(path.clone());
    for raw in ["not json", "[]", r#"{"access":"unknown","keep":4}"#] {
        std::fs::write(&path, raw).unwrap();
        assert!(agent::tools_for(&w.rt.state.agents).is_empty());
        assert!(w.agent("list_canvases", json!({})).is_err());
        w.script_menu("agents");
        w.rt.click("agents-change");
        w.press(Key::Escape);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
    }
}

#[test]
fn mcp_mc6_agents_panel_waits_for_drafts_and_drags() {
    let mut w = Window::open();
    w.rt.click("table-0-rename");
    w.keys("Draft");
    let available = |w: &Window| {
        w.rt.state
            .menu_items()
            .iter()
            .find(|m| m.item_id() == "agents")
            .unwrap()
            .is_enabled()
    };
    assert!(!available(&w));
    assert_eq!(w.rt.state.title.text, "Draft");
    w.press(Key::Escape);
    w.rt.state.pressing = true;
    assert!(!available(&w));
    w.rt.state.pressing = false;
    w.script_menu("agents");
    assert!(w.rt.find("agents-dialog").is_some());
    w.press(Key::Escape);
    assert!(!w.rt.state.agents.visible);
}

#[test]
fn mcp_mc5_lifecycle_waits_for_find_and_replace_without_losing_drafts() {
    let mut w = Window::open();
    let other = w.agent("create_canvas", json!({"name": "Other"})).unwrap();
    let id = w.rt.state.projects[0].id;
    w.agent("open_canvas", json!({"canvas": id})).unwrap();
    w.rt.update(|s, tx| s.act("find-replace", tx));
    w.rt.frame(FRAME);
    w.keys("sales");
    w.rt.click("find-replacement");
    w.keys("Income");
    for (tool, args) in [
        ("create_canvas", json!({"name": "New"})),
        ("delete_canvas", json!({"id": other["id"], "name": "Other"})),
        ("duplicate_canvas", json!({"canvas": id})),
        ("open_canvas", json!({"canvas": other["id"]})),
    ] {
        assert!(w.agent(tool, args).is_err());
        assert_eq!(w.rt.state.project().id, id);
        assert!(w.rt.state.find.visible);
    }
    w.rt.click("replace-all");
    assert_eq!(w.input(0, 1, 0), "Income");
}

#[test]
#[cfg(target_os = "macos")]
fn mcp_mc5_saved_scripts_cannot_switch_or_delete_their_canvas() {
    let mut w = Window::open();
    let other = w.agent("create_canvas", json!({"name": "Other"})).unwrap();
    let source = format!(
        "tool('delete_canvas', {{id: '{}', name: 'Other'}}); print('finished');",
        other["id"].as_str().unwrap()
    );
    let script = w.saved_script(&source);
    w.agent("run_script", json!({"script": script})).unwrap();
    w.finish_script();
    let output = w.agent("read_script_output", json!({})).unwrap();
    assert!(output.to_string().contains("script"));
    assert_eq!(w.rt.state.projects.len(), 2);
    assert_eq!(json!(w.rt.state.project().id), other["id"]);
    assert!(w.rt.state.deleted.is_empty());
}

#[test]
fn mcp_mc5_creates_opens_renames_and_duplicates_canvases_with_stable_copies() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let original = w.rt.state.project().id;
    let created = w.agent("create_canvas", json!({"name": "Budget"})).unwrap();
    let renamed = w
        .agent(
            "rename_canvas",
            json!({"canvas": created["id"], "name": "Plan"}),
        )
        .unwrap();
    assert_eq!(created["id"], renamed["id"]);
    assert_eq!(w.rt.state.project().name, "Plan");
    let text = w.agent("create_text", json!({"text": "Heading"})).unwrap();
    let old_table = w.rt.state.project().tables[0].id;
    let copy = w
        .agent(
            "duplicate_canvas",
            json!({"canvas": created["id"], "name": "Plan copy"}),
        )
        .unwrap();
    assert_ne!(copy["id"], created["id"]);
    assert_ne!(w.rt.state.project().tables[0].id, old_table);
    assert_ne!(
        w.rt.state.project().charts[0].id.to_string(),
        text["id"].as_str().unwrap()
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.projects.len(), 2);
    w.rt.update(|s, tx| s.act("redo", tx));
    let opened = w.agent("open_canvas", json!({"canvas": original})).unwrap();
    assert_eq!(opened["id"], json!(original));
    w.rt.frame(1.0);
    drop(w);
    let reopened = file.open();
    assert_eq!(reopened.rt.state.projects.len(), 3);
    assert_eq!(reopened.rt.state.project().id, original);
}

#[test]
fn mcp_mc5_deletes_only_matching_ids_and_names_to_recently_deleted_and_undoes() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let (id, name) = (w.rt.state.project().id, w.rt.state.project().name.clone());
    for args in [
        json!({"id": id}),
        json!({"id": id, "name": "Stale name"}),
        json!({"id": name, "name": name}),
    ] {
        assert!(w.agent("delete_canvas", args).is_err());
        assert_eq!(w.rt.state.project().id, id);
        assert!(w.rt.state.deleted.is_empty());
    }
    let out = w
        .agent("delete_canvas", json!({"id": id, "name": name}))
        .unwrap();
    assert_eq!(out["recently_deleted"], true);
    assert_eq!(w.rt.state.deleted[0].id, id);
    assert_eq!(w.rt.state.projects.len(), 1);
    assert_ne!(w.rt.state.project().id, id);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().id, id);
    assert!(w.rt.state.deleted.is_empty());
    w.rt.update(|s, tx| s.act("redo", tx));
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().rt.state.deleted[0].id, id);
}

#[test]
fn mcp_mc5_bad_names_no_ops_and_typing_leave_canvases_unchanged() {
    let mut w = Window::open();
    let (id, name) = (w.rt.state.project().id, w.rt.state.project().name.clone());
    let before = w.agent("list_canvases", json!({})).unwrap();
    for (tool, args) in [
        ("create_canvas", json!({"name": ""})),
        ("create_canvas", json!({"name": name})),
        ("rename_canvas", json!({"canvas": id, "name": name})),
        ("duplicate_canvas", json!({"canvas": id, "name": name})),
        ("open_canvas", json!({"canvas": "missing"})),
        ("create_canvas", json!({"id": id})),
        ("create_canvas", json!({"canvas": id})),
        ("open_canvas", json!({"canvas": id, "name": "New"})),
        ("create_canvas", json!({"name": null})),
        (
            "delete_canvas",
            json!({"id": id, "name": name, "permanent": true}),
        ),
    ] {
        assert!(w.agent(tool, args).is_err());
        assert_eq!(w.agent("list_canvases", json!({})).unwrap(), before);
    }
    w.rt.click("table-0-rename");
    w.keys("Draft");
    assert!(w.agent("create_canvas", json!({"name": "New"})).is_err());
    assert_eq!(w.rt.state.title.text, "Draft");
}

#[test]
#[cfg(target_os = "macos")]
fn mcp_mc4_script_editor_calls_keep_their_allowed_execution_context() {
    let mut w = Window::open();
    w.script_menu("script-new");
    w.shortcut('a');
    w.keys("print('ready');");
    w.rt.state.scripts.calling = true;
    let out = w.agent(
        "edit",
        json!({"calls": [
            {"tool": "write_cells", "arguments": {"table": "Revenue", "start": "B2", "rows": [[7]]}}
        ]}),
    );
    w.rt.state.scripts.calling = false;
    out.unwrap();
    assert_eq!(w.rt.state.project().results.display(0, B2), "$7.00");
    assert_eq!(w.rt.state.scripts.saved[0].source, "print('ready');");
}

#[test]
fn mcp_mc4_restored_implicit_widths_are_a_no_op_and_keep_redo() {
    let mut w = Window::open();
    w.agent(
        "format_cells",
        json!({"table": "Revenue", "range": "B2", "italic": true}),
    )
    .unwrap();
    w.shortcut('z');
    let before = w.rt.state.project().tables[0].clone();
    let out = w.agent(
        "edit",
        json!({"calls": [
            {"tool": "format_table", "arguments": {"table": "Revenue", "widths": {"A": 180}}},
            {"tool": "format_table", "arguments": {"table": "Revenue", "widths": {"A": 104}}}
        ]}),
    );
    assert!(out.is_err());
    assert!(before.same(&w.rt.state.project().tables[0]));
    w.rt.update(|s, tx| s.act("redo", tx));
    assert!(w.rt.state.project().tables[0].sheet.style(B2).italic);
}

#[test]
fn mcp_mc4_unchanged_canvases_keep_their_original_calculation_moment() {
    let mut w = Window::open();
    w.menu("project-0", "duplicate");
    w.rt.update(|s, _| {
        s.projects[0].tables[0]
            .sheet
            .enter(Pos::new(0, 0), "=RAND()");
        s.projects[0].recalculate();
    });
    let moment = w.rt.state.projects[0].results.moment();
    let value = w.rt.state.projects[0].results.value(0, Pos::new(0, 0));
    let (a, b) = (
        w.rt.state.projects[0].tables[0].id,
        w.rt.state.projects[1].tables[0].id,
    );
    w.agent(
        "edit",
        json!({"calls": [
            {"tool": "write_cells", "arguments": {"table": a, "start": "B2", "rows": [["$4800"]]}},
            {"tool": "write_cells", "arguments": {"table": b, "start": "B2", "rows": [[9]]}}
        ]}),
    )
    .unwrap();
    assert_eq!(w.rt.state.projects[0].results.moment(), moment);
    assert_eq!(
        w.rt.state.projects[0].results.value(0, Pos::new(0, 0)),
        value
    );
}

#[test]
fn mcp_mc4_pending_cut_follows_every_splice_in_the_batch() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.shortcut('x');
    w.agent("edit", json!({"calls": [
        {"tool": "edit_columns", "arguments": {"table": "Revenue", "range": "B:B", "action": "insert_before"}},
        {"tool": "edit_rows", "arguments": {"table": "Revenue", "range": "3:3", "action": "insert_before"}},
        {"tool": "format_cells", "arguments": {"table": "Revenue", "range": "B2", "format": "Auto", "size": 20}},
        {"tool": "write_cells", "arguments": {"table": "Revenue", "start": "B2", "rows": [["$4800"]]}},
        {"tool": "format_cells", "arguments": {"table": "Revenue", "range": "B2", "clear": true}}
    ]})).unwrap();
    w.rt.click("table-0-B3");
    w.shortcut('v');
    assert_eq!(w.input(0, 1, 1), "$4800");
    assert_eq!(w.input(0, 2, 1), "$4800");
    assert_eq!(w.input(0, 1, 2), "");
    assert!(w.rt.state.notice.unwrap().contains("cut cells changed"));
}

#[test]
fn mcp_mc4_mixed_edits_commit_together_save_and_undo_once() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let before = w.rt.state.project().tables.clone();
    let out = w.agent("edit", json!({"calls": [
        {"tool": "write_cells", "arguments": {"table": "Revenue", "start": "B2", "rows": [[6000]]}},
        {"tool": "format_cells", "arguments": {"table": "Revenue", "range": "B2", "bold": true, "format": "Currency", "currency": "EUR"}},
        {"tool": "create_table", "arguments": {"name": "Budget", "rows": [["Name", "Amount"], ["Rent", 100]]}},
        {"tool": "format_table", "arguments": {"table": "Budget", "name": "Plan", "widths": {"A": 180}}},
        {"tool": "create_chart", "arguments": {"table": "Plan"}},
        {"tool": "create_text", "arguments": {"text": "Plan heading", "bold": true}}
    ]})).unwrap();
    assert_eq!(out["results"].as_array().unwrap().len(), 6);
    assert_eq!(w.rt.state.project().charts.len(), 2);
    assert_eq!(w.rt.state.project().tables[2].name, "Plan");
    assert_eq!(w.rt.state.project().results.display(0, B2), "€6,000.00");
    let saved = w.rt.state.project().tables.clone();
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables.len(), 2);
    assert!(w.rt.state.project().charts.is_empty());
    assert!(
        before
            .iter()
            .zip(&w.rt.state.project().tables)
            .all(|(a, b)| a.same(b))
    );
    w.rt.update(|s, tx| s.act("redo", tx));
    assert_eq!(
        w.rt.state.project().charts[0].id.to_string(),
        out["results"][4]["id"].as_str().unwrap()
    );
    w.rt.frame(1.0);
    drop(w);
    let reopened = file.open();
    assert_eq!(reopened.rt.state.project().charts.len(), 2);
    assert!(
        saved
            .iter()
            .zip(&reopened.rt.state.project().tables)
            .all(|(a, b)| a.same(b))
    );
}

#[test]
fn mcp_mc4_late_failure_changes_nothing_and_preserves_redo_and_footer() {
    let mut w = Window::open();
    w.agent(
        "format_cells",
        json!({"table": "Revenue", "range": "B2", "italic": true}),
    )
    .unwrap();
    w.shortcut('z');
    let before = w.rt.state.project().tables.clone();
    let moment = w.rt.state.project().results.moment();
    let said = w.rt.state.said.as_ref().map(|s| s.message.clone());
    let args = json!({"calls": [
        {"tool": "write_cells", "arguments": {"table": "Revenue", "start": "B2", "rows": [[7000]]}},
        {"tool": "format_table", "arguments": {"table": "Revenue", "widths": {"Z": 100}}}
    ]});
    assert!(w.agent("edit", args).unwrap_err().contains("2"));
    assert!(w.agent("edit", json!({"calls": [
        {"tool": "write_cells", "arguments": {"table": "Revenue", "start": "B2", "rows": [[7000]]}},
        {"tool": "read_table", "arguments": {"table": "Revenue"}}
    ]})).unwrap_err().contains("2"));
    assert!(
        before
            .iter()
            .zip(&w.rt.state.project().tables)
            .all(|(a, b)| a.same(b))
    );
    assert_eq!(w.rt.state.project().results.moment(), moment);
    assert_eq!(w.rt.state.said.as_ref().map(|s| s.message.clone()), said);
    w.rt.update(|s, tx| s.act("redo", tx));
    assert!(w.rt.state.project().tables[0].sheet.style(B2).italic);
}

#[test]
fn mcp_mc4_cross_canvas_edits_are_one_step_and_drags_block_the_batch() {
    let mut w = Window::open();
    w.menu("project-0", "duplicate");
    let a = w.rt.state.projects[0].tables[0].id;
    let b = w.rt.state.projects[1].tables[0].id;
    let args = json!({"calls": [
        {"tool": "write_cells", "arguments": {"table": a, "start": "B2", "rows": [[7]]}},
        {"tool": "write_cells", "arguments": {"table": b, "start": "B2", "rows": [[9]]}}
    ]});
    w.agent("edit", args.clone()).unwrap();
    assert_eq!(w.rt.state.projects[0].results.display(0, B2), "$7.00");
    assert_eq!(w.rt.state.projects[1].results.display(0, B2), "$9.00");
    w.shortcut('z');
    for p in &w.rt.state.projects {
        assert_eq!(p.results.display(0, B2), "$4,800.00");
    }
    let (x, y) = w.at("table-0-B2");
    w.rt.pointer_down(x, y);
    assert!(w.agent("edit", args).is_err());
    w.rt.pointer_up(x, y);
}

#[test]
fn mcp_mc4_empty_recursive_read_only_and_net_unchanged_batches_are_errors() {
    let mut w = Window::open();
    for calls in [
        json!([]),
        json!([{"tool": "edit", "arguments": {"calls": []}}]),
        json!([{"tool": "read_table", "arguments": {"table": "Revenue"}}]),
        json!([
            {"tool": "format_cells", "arguments": {"table": "Revenue", "range": "B2", "bold": true}},
            {"tool": "format_cells", "arguments": {"table": "Revenue", "range": "B2", "bold": false}}
        ]),
    ] {
        assert!(w.agent("edit", json!({"calls": calls})).is_err());
    }
    assert!(!w.rt.state.project().tables[0].sheet.style(B2).bold);
}

#[test]
fn mcp_mc3_plain_text_inherited_by_a_new_row_gets_a_formula_warning() {
    for range in ["A2:A3", "A2:A4"] {
        let mut w = Window::open();
        w.agent(
            "create_table",
            json!({"name": "Channels", "rows": [["Channel"], ["Online"], ["Retail"], [""]]}),
        )
        .unwrap();
        w.agent(
            "format_cells",
            json!({"table": "Channels", "range": range, "format": "Text"}),
        )
        .unwrap();
        let before = w.rt.state.project().tables[2].clone();
        let expected = w.rt.state.project().results.display(0, Pos::new(0, 3));
        let out = w
            .agent(
                "check_formula",
                json!({"table": "Channels", "cell": "A4", "formula": "=Revenue::A4"}),
            )
            .unwrap();
        assert_eq!(out["value"], expected);
        assert!(out["warning"].is_string());
        assert!(before.same(&w.rt.state.project().tables[2]));
    }
}

#[test]
fn mcp_mc3_pivot_destinations_and_retained_outside_cells_are_not_used() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.update(|s, tx| s.act("add-pivot", tx));
    let name = w.rt.state.project().tables.last().unwrap().name.clone();
    assert!(
        w.agent(
            "check_formula",
            json!({"table": name, "cell": "B2", "formula": "=42"})
        )
        .is_err()
    );
    let mut w = Window::open();
    w.rt.state.project_mut().tables[0].cols = 2;
    let out = w
        .agent(
            "find_cells",
            json!({"table": "Revenue", "query": "SUM", "in": "formulas"}),
        )
        .unwrap();
    assert_eq!(out["matches"].as_array().unwrap().len(), 1);
    assert_eq!(out["matches"][0]["cell"], "B6");
}

#[test]
fn mcp_mc3_numeric_zero_finds_only_numbers_not_formatted_blanks_or_booleans() {
    let mut w = Window::open();
    w.agent(
        "create_table",
        json!({"name": "Balances", "header_row": false, "rows": [[""], [0], [false]]}),
    )
    .unwrap();
    w.agent(
        "format_cells",
        json!({"table": "Balances", "range": "A1:A3", "format": "Currency"}),
    )
    .unwrap();
    let out = w
        .agent(
            "find_cells",
            json!({"table": "Balances", "query": 0, "limit": 1}),
        )
        .unwrap();
    assert_eq!(out["matches"][0]["cell"], "A2");
    assert_eq!(out["more"], 0);
}

#[test]
fn mcp_mc3_formula_previews_include_automatic_row_continuation() {
    let mut w = Window::open();
    w.agent("create_table", json!({"name": "Profit", "rows": [["Cost", "Profit"], ["=Revenue::C2", ""], ["=Revenue::C3", ""], ["", ""]]})).unwrap();
    let before = w.rt.state.project().tables[2].clone();
    let formula = "=Revenue::B4-A4";
    let out = w
        .agent(
            "check_formula",
            json!({"table": "Profit", "cell": "B4", "formula": formula}),
        )
        .unwrap();
    assert_eq!(out["value"], 1300);
    assert!(before.same(&w.rt.state.project().tables[2]));
    w.agent(
        "write_cells",
        json!({"table": "Profit", "start": "B4", "rows": [[formula]]}),
    )
    .unwrap();
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(1, 3)),
        crate::engine::Value::Num(1300.0)
    );
    assert_eq!(w.input(2, 0, 3), "=Revenue::C4");
}

#[test]
fn mcp_mc3_checks_formulas_with_references_and_errors_without_writing() {
    let mut w = Window::open();
    w.agent(
        "create_table",
        json!({"name": "Words", "header_row": false, "rows": [["hello"]]}),
    )
    .unwrap();
    w.agent(
        "format_cells",
        json!({"table": "Words", "range": "A1", "format": "Text"}),
    )
    .unwrap();
    let before = w.rt.state.project().tables.clone();
    let moment = w.rt.state.project().results.moment();
    let out = w
        .agent(
            "check_formula",
            json!({"table": "Summary", "cell": "B2", "formula": "=SUM(Revenue::B2:B5)"}),
        )
        .unwrap();
    assert_eq!(out["value"], 12000);
    assert_eq!(out["references"][0]["table"], json!(before[0].id));
    assert_eq!(out["references"][0]["range"], "B2:B5");
    let error = w
        .agent(
            "check_formula",
            json!({"table": "Summary", "cell": "B2", "formula": "=1/0"}),
        )
        .unwrap();
    assert_eq!(error["error"]["code"], "#DIV/0!");
    assert!(!error["error"]["explanation"].as_str().unwrap().is_empty());
    let text = w
        .agent(
            "check_formula",
            json!({"table": "Words", "cell": "A1", "formula": "=1+1"}),
        )
        .unwrap();
    assert_eq!(text["value"], 2);
    assert!(text["warning"].is_string());
    for args in [
        json!({"table": "Summary", "cell": "B2:C3", "formula": "=2"}),
        json!({"table": "Summary", "cell": "Z99", "formula": "=2"}),
        json!({"table": "Summary", "cell": "B2", "formula": "2+2"}),
    ] {
        assert!(w.agent("check_formula", args).is_err());
    }
    assert!(
        before
            .iter()
            .zip(&w.rt.state.project().tables)
            .all(|(a, b)| a.same(b))
    );
    assert_eq!(w.rt.state.project().results.moment(), moment);
}

#[test]
fn mcp_mc3_finds_text_numbers_and_formulas_including_hidden_cells() {
    let mut w = Window::open();
    w.agent(
        "write_cells",
        json!({"table": "Revenue", "start": "B2", "rows": [["=0.1+0.2"]]}),
    )
    .unwrap();
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "3:3", "action": "hide"}),
    )
    .unwrap();
    let before = w.rt.state.project().tables.clone();
    let out = w
        .agent("find_cells", json!({"table": "Revenue", "query": 0.3}))
        .unwrap();
    assert_eq!(out["matches"][0]["cell"], "B2");
    let out = w
        .agent("find_cells", json!({"table": "Revenue", "query": "reta"}))
        .unwrap();
    assert_eq!(out["matches"][0]["cell"], "A3");
    assert_eq!(out["matches"][0]["hidden"], true);
    let out = w
        .agent(
            "find_cells",
            json!({"query": "SUM", "in": "formulas", "limit": 1}),
        )
        .unwrap();
    assert_eq!(out["matches"].as_array().unwrap().len(), 1);
    assert!(out["more"].as_u64().unwrap() > 0);
    assert!(
        before
            .iter()
            .zip(&w.rt.state.project().tables)
            .all(|(a, b)| a.same(b))
    );
    assert!(
        w.agent(
            "find_cells",
            json!({"table": "Revenue", "canvas": "Sales overview", "query": "a"})
        )
        .is_err()
    );
}

#[test]
fn mcp_mc3_common_function_examples_work_and_reads_preserve_redo() {
    let mut w = Window::open();
    w.agent("create_table", json!({"name": "Examples", "header_row": false, "rows": [[1,10,"",0],[2,20,"",0],[3,30,"",0],[4,40,"",0],[5,50,"",0]]})).unwrap();
    let functions = w.agent("describe_functions", json!({})).unwrap();
    for f in functions["functions"].as_array().unwrap() {
        assert!(!f["arguments"].as_str().unwrap().is_empty() || f["name"] == "TODAY");
        let out = w
            .agent(
                "check_formula",
                json!({"table": "Examples", "cell": "D1", "formula": f["example"]}),
            )
            .unwrap();
        assert!(out.get("error").is_none(), "{}: {}", f["name"], out);
    }
    let logic = w
        .agent("describe_functions", json!({"topic": "Logic"}))
        .unwrap();
    assert!(
        logic["functions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["name"] == "IF")
    );
    w.agent(
        "format_cells",
        json!({"table": "Revenue", "range": "B2", "bold": true}),
    )
    .unwrap();
    w.shortcut('z');
    w.agent(
        "check_formula",
        json!({"table": "Summary", "cell": "B2", "formula": "=42"}),
    )
    .unwrap();
    w.agent("find_cells", json!({"query": "SUM", "in": "formulas"}))
        .unwrap();
    w.agent("describe_functions", json!({"name": "SUM"}))
        .unwrap();
    w.rt.update(|s, tx| s.act("redo", tx));
    assert!(w.rt.state.project().tables[0].sheet.style(B2).bold);
}

#[test]
fn mcp_mc2_replacing_and_clearing_filters_keeps_whole_columns_selected() {
    let mut w = Window::open();
    w.agent("create_table", json!({"name": "Orders", "header_row": false, "rows": [["Closed", 1], ["Open", 2], ["Open", 3]]})).unwrap();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.active = (2, Pos::new(0, 0));
        p.far = Some(Pos::new(1, 2));
    });
    w.agent(
        "filter_table",
        json!({"table": "Orders", "filters": [{"column": "A", "values": ["Open"]}]}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().active, (2, Pos::new(0, 1)));
    assert_eq!(w.rt.state.project().far, Some(Pos::new(1, 2)));
    w.shortcut('c');
    w.agent(
        "filter_table",
        json!({"table": "Orders", "filters": [{"column": "A", "values": ["Closed"]}]}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().active, (2, Pos::new(0, 0)));
    assert_eq!(w.rt.state.project().far, Some(Pos::new(1, 2)));
    w.agent("filter_table", json!({"table": "Orders", "filters": []}))
        .unwrap();
    assert_eq!(
        w.rt.state.project().range(),
        Rect::new(Pos::new(0, 0), Pos::new(1, 2))
    );
    for reverse in [false, true] {
        let mut w = Window::open();
        w.agent("create_table", json!({"name": "Orders", "header_row": false, "rows": [["Closed", 200], ["Open", 150], ["Open", 50], ["Open", 120]]})).unwrap();
        w.rt.update(|s, _| {
            s.project_mut().active = (2, Pos::new(0, 0));
            s.project_mut().far = Some(Pos::new(1, 3));
        });
        let mut filters = vec![
            json!({"column": "A", "values": ["Open"]}),
            json!({"column": "B", "test": "AtLeast", "values": ["100"]}),
        ];
        if reverse {
            filters.reverse();
        }
        w.agent(
            "filter_table",
            json!({"table": "Orders", "filters": filters}),
        )
        .unwrap();
        assert_eq!(w.rt.state.project().active, (2, Pos::new(0, 1)));
        assert_eq!(w.rt.state.project().far, Some(Pos::new(1, 3)));
        assert_eq!(
            w.rt.state.project().tables[2]
                .visible_rows()
                .collect::<Vec<_>>(),
            vec![1, 3]
        );
    }
}

#[test]
fn mcp_mc2_filters_do_not_reveal_manually_hidden_cells() {
    let mut w = Window::open();
    w.agent(
        "create_table",
        json!({"name": "States", "header_row": false, "rows": [["Open"], ["Done"]]}),
    )
    .unwrap();
    w.agent(
        "edit_rows",
        json!({"table": "States", "range": "1:1", "action": "hide"}),
    )
    .unwrap();
    let before = w.rt.state.project().tables[2].clone();
    assert!(
        w.agent(
            "filter_table",
            json!({"table": "States", "filters": [{"column": "A", "values": ["Open"]}]})
        )
        .is_err()
    );
    assert!(before.same(&w.rt.state.project().tables[2]));
    w.agent(
        "filter_table",
        json!({"table": "States", "filters": [{"column": "A", "values": ["Done"]}]}),
    )
    .unwrap();
    assert!(w.rt.state.project().tables[2].hidden_rows.contains(&0));
}

#[test]
fn mcp_mc2_multi_column_sort_is_stable_and_preserves_hidden_rows_and_footer() {
    let mut w = Window::open();
    w.agent(
        "create_table",
        json!({"name": "Jobs", "footer_row": true, "rows": [
            ["Team", "Score", "Name"], ["B", 2, "second"], ["A", 1, "first"],
            ["A", 1, "tie"], ["", 0, "blank"], ["Total", "=SUM(B2:B5)", ""]
        ]}),
    )
    .unwrap();
    let before = w.rt.state.project().tables[2].clone();
    let args =
        json!({"table": "Jobs", "by": [{"column": "A"}, {"column": "B", "descending": true}]});
    w.agent("sort_table", args.clone()).unwrap();
    let names: Vec<_> = (1..5).map(|row| w.input(2, 2, row)).collect();
    assert_eq!(names, ["first", "tie", "second", "blank"]);
    assert_eq!(w.input(2, 0, 5), "Total");
    let moment = w.rt.state.project().results.moment();
    assert!(w.agent("sort_table", args.clone()).is_err());
    assert_eq!(w.rt.state.project().results.moment(), moment);
    w.shortcut('z');
    assert!(before.same(&w.rt.state.project().tables[2]));
    w.rt.click("table-0-B2");
    w.agent(
        "edit_rows",
        json!({"table": "Jobs", "range": "3:3", "action": "hide"}),
    )
    .unwrap();
    w.agent("sort_table", args).unwrap();
    assert_eq!(w.input(2, 2, 2), "first");
    assert_eq!(w.input(2, 2, 1), "tie");
    assert_eq!(w.input(2, 0, 5), "Total");
    w.agent("sort_table", json!({"table": "Jobs", "by": []}))
        .unwrap();
    assert!(w.rt.state.project().tables[2].sort.is_empty());
}

#[test]
fn mcp_mc2_filters_share_text_number_date_rules_and_save_and_undo() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.agent(
        "create_table",
        json!({"name": "Items", "rows": [
            ["Kind", "Amount", "Date"], ["Rent", 5, "2026-03-01"],
            ["Food", 10, "2026-03-02"], ["Rent", 20, "2026-04-01"]
        ]}),
    )
    .unwrap();
    let before = w.rt.state.project().tables[2].clone();
    let args = json!({"table": "Items", "filters": [
        {"column": "A", "values": ["Rent"]},
        {"column": "B", "test": "AtLeast", "values": ["10"]},
        {"column": "C", "test": "Less", "values": ["2026-05-01"]}
    ]});
    let out = w.agent("filter_table", args.clone()).unwrap();
    assert_eq!(out["visible_rows"], json!([1, 4]));
    let saved = w.rt.state.project().tables[2].clone();
    assert!(before.sheet.same(&saved.sheet));
    w.shortcut('z');
    assert!(before.same(&w.rt.state.project().tables[2]));
    w.rt.update(|s, tx| s.act("redo", tx));
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert!(saved.same(&w.rt.state.project().tables[2]));
    w.agent("filter_table", json!({"table": "Items", "filters": []}))
        .unwrap();
    assert!(w.rt.state.project().tables[2].filter.is_none());
    assert!(
        w.agent("filter_table", json!({"table": "Items", "filters": []}))
            .is_err()
    );
}

#[test]
fn mcp_mc2_bad_sort_and_filter_requests_are_atomic_and_wait_for_typing() {
    let mut w = Window::open();
    let before = w.rt.state.project().tables[0].clone();
    let moment = w.rt.state.project().results.moment();
    for (tool, fields) in [
        (
            "sort_table",
            json!({"by": [{"column": "A"}, {"column": "a"}]}),
        ),
        ("sort_table", json!({"by": [{"column": "Z"}]})),
        (
            "sort_table",
            json!({"by": [{"column": "B", "descending": null}]}),
        ),
        (
            "filter_table",
            json!({"filters": [{"column": "B", "test": "Between", "values": ["1"]}]}),
        ),
        (
            "filter_table",
            json!({"filters": [{"column": "B", "test": "More", "values": ["bad"]}]}),
        ),
        (
            "filter_table",
            json!({"filters": [{"column": "A", "values": ["Online"]}, {"column": "a", "values": []}]}),
        ),
        (
            "filter_table",
            json!({"filters": [{"column": "Z", "values": []}]}),
        ),
    ] {
        let mut args = fields;
        args["table"] = json!("Revenue");
        assert!(w.agent(tool, args).is_err());
        assert!(before.same(&w.rt.state.project().tables[0]));
        assert_eq!(w.rt.state.project().results.moment(), moment);
    }
    w.rt.click("table-0-rename");
    w.keys("Draft");
    assert!(
        w.agent(
            "sort_table",
            json!({"table": "Revenue", "by": [{"column": "B"}]})
        )
        .is_err()
    );
    assert_eq!(w.rt.state.title.text, "Draft");
    w.press(Key::Escape);
    w.rt.state.project_mut().google = Some(serde_json::from_value(json!({
        "spreadsheet_id": "test", "account_id": "test", "last_seen_version": null, "baseline": null
    })).unwrap());
    w.rt.state.project_mut().tables[0].sheet_id = Some(7);
    assert!(
        w.agent(
            "sort_table",
            json!({"table": "Revenue", "by": [{"column": "B"}]})
        )
        .unwrap_err()
        .contains("Google Sheets")
    );
}

#[test]
fn mcp_mc1_source_edits_keep_filtered_selections_keyboard_accessible() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.keep_rows(
            1,
            3,
            Some(filters::Keep::Rule(rules::Test::More, vec!["0".into()])),
        );
        p.active = (1, B2);
        p.far = Some(Pos::new(1, 4));
    });
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "5:5", "action": "delete"}),
    )
    .unwrap();
    assert!(w.rt.state.project().tables[1].visible(w.rt.state.project().active.1));
    assert_eq!(w.rt.state.project().range().min.row, 3);
    w.press(Key::Down);
    assert!(w.rt.state.project().tables[1].visible(w.rt.state.project().active.1));
}

#[test]
fn mcp_mc1_unaffected_filtered_column_selections_stay_whole() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.keep_rows(0, 0, Some(filters::Keep::only("Online".into())));
        p.active = (0, Pos::new(1, 0));
        p.far = Some(Pos::new(1, 5));
    });
    w.agent(
        "edit_columns",
        json!({"table": "Summary", "range": "C:C", "action": "hide"}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().far, Some(Pos::new(1, 5)));
}

#[test]
fn mcp_mc1_header_deletion_keeps_the_original_data_selection() {
    let mut w = Window::open();
    w.rt.click("table-0-B3");
    let kept = w.rt.state.project().tables[0].sheet.input(B2).to_owned();
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "4:4", "action": "hide"}),
    )
    .unwrap();
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "header", "action": "delete"}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().active, (0, B2));
    w.press(Key::Backspace);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(1, 0)),
        kept
    );
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "");
}

#[test]
fn mcp_mc1_explicit_insertions_do_not_expand_to_hidden_leading_rows() {
    let mut w = Window::open();
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "1:4", "action": "hide"}),
    )
    .unwrap();
    let old = w.rt.state.project().tables[0]
        .sheet
        .input(Pos::new(0, 4))
        .to_owned();
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "5:6", "action": "insert_before"}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().tables[0].rows, 8);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 6)),
        old
    );
}

#[test]
fn mcp_mc1_selections_keep_only_surviving_visible_cells() {
    for action in ["delete", "hide"] {
        for reverse in [false, true] {
            let mut w = Window::open();
            let header = w.rt.state.project().tables[0]
                .sheet
                .input(Pos::new(1, 0))
                .to_owned();
            w.rt.update(|s, _| {
                let p = s.project_mut();
                p.active = (0, Pos::new(1, if reverse { 4 } else { 2 }));
                p.far = Some(Pos::new(1, if reverse { 2 } else { 4 }));
            });
            w.agent(
                "edit_rows",
                json!({"table": "Revenue", "range": "5:5", "action": action}),
            )
            .unwrap();
            assert_eq!(
                w.rt.state.project().range(),
                Rect::new(Pos::new(1, 2), Pos::new(1, 3))
            );
            assert_eq!(
                w.rt.state.project().active.1.row,
                if reverse { 3 } else { 2 }
            );
            w.press(Key::Backspace);
            let last = w.rt.state.project().tables[0].rows - 1;
            assert!(
                w.rt.state.project().tables[0]
                    .sheet
                    .input(Pos::new(1, last))
                    .starts_with("=SUM")
            );
            assert_eq!(
                w.rt.state.project().tables[0].sheet.input(Pos::new(1, 0)),
                header
            );
        }
    }
}

#[test]
fn mcp_mc1_source_edits_clamp_pivot_selections_before_charting_and_saving() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.rt.update(|s, tx| s.act("add-pivot", tx));
    let i = w.rt.state.project().tables.len() - 1;
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.active = (i, Pos::new(1, 0));
        p.far = Some(Pos::new(1, p.tables[i].rows - 1));
    });
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "5:5", "action": "delete"}),
    )
    .unwrap();
    assert!(w.rt.state.project().range().max.row < w.rt.state.project().tables[i].rows);
    w.rt.update(|s, tx| s.act("add-chart", tx));
    w.rt.frame(1.0);
    assert!(!w.rt.state.save_status().2);
    drop(w);
    assert!(!file.open().rt.state.project().charts.is_empty());
}

#[test]
fn mcp_mc1_pivots_linked_tables_and_short_footers_are_protected() {
    let mut w = Window::open();
    w.rt.update(|s, tx| s.act("add-pivot", tx));
    let name = w.rt.state.project().tables.last().unwrap().name.clone();
    assert!(
        w.agent(
            "edit_rows",
            json!({"table": name, "range": "2:2", "action": "insert_before"})
        )
        .is_err()
    );
    assert!(
        w.agent(
            "edit_rows",
            json!({"table": name, "range": "2:2", "action": "hide"})
        )
        .is_err()
    );
    w.agent(
        "create_table",
        json!({"name": "Two", "rows": [["Heading"], [1]], "footer_row": true}),
    )
    .unwrap();
    let before = w.rt.state.project().tables.last().unwrap().clone();
    assert!(
        w.agent(
            "edit_rows",
            json!({"table": "Two", "range": "header", "action": "delete"})
        )
        .is_err()
    );
    assert!(before.same(w.rt.state.project().tables.last().unwrap()));
    w.rt.state.project_mut().google = Some(
        serde_json::from_value(json!({
            "spreadsheet_id": "test", "account_id": "test",
            "last_seen_version": null, "baseline": null
        }))
        .unwrap(),
    );
    w.rt.state.project_mut().tables[0].sheet_id = Some(7);
    assert!(
        w.agent(
            "edit_columns",
            json!({"table": "Revenue", "range": "B:B", "action": "delete"})
        )
        .unwrap_err()
        .contains("Google Sheets")
    );
}

#[test]
fn mcp_mc1_inserts_deletes_rewrites_references_and_saves_with_undo() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let before = w.rt.state.project().tables[0].clone();
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "3:4", "action": "insert_before"}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().tables[0].rows, before.rows + 2);
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(B2),
        "=SUM(Revenue::B2:B7)"
    );
    w.shortcut('z');
    assert!(before.same(&w.rt.state.project().tables[0]));
    w.rt.click("table-0-B2");
    w.agent(
        "edit_columns",
        json!({"table": "Revenue", "range": "B:B", "action": "insert_before"}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().active, (0, Pos::new(2, 1)));
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(B2),
        "=SUM(Revenue::C2:C5)"
    );
    let saved = w.rt.state.project().tables[0].clone();
    let deleted = w
        .agent(
            "edit_columns",
            json!({"table": "Revenue", "range": "C:C", "action": "delete"}),
        )
        .unwrap();
    assert_eq!(deleted["deleted"]["C2"]["input"], "$4800");
    assert_eq!(deleted["deleted"]["C2"]["value"], "$4,800.00");
    assert!(
        w.rt.state.project().tables[1]
            .sheet
            .input(B2)
            .contains("#REF!")
    );
    w.shortcut('z');
    assert!(saved.same(&w.rt.state.project().tables[0]));
    w.rt.frame(1.0);
    drop(w);
    assert!(saved.same(&file.open().rt.state.project().tables[0]));
}

#[test]
fn mcp_mc1_names_protect_headers_footers_and_invalid_ranges() {
    let mut w = Window::open();
    w.rt.update(|s, tx| {
        s.project_mut().active = (0, B2);
        if !s.project().tables[0].footer {
            s.act("footer", tx);
        }
        if !s.project().tables[0].header_col {
            s.act("header-col", tx);
        }
    });
    let before = w.rt.state.project().tables[0].clone();
    for (tool, range, action) in [
        ("edit_rows", "1:2", "delete"),
        ("edit_rows", "6:6", "delete"),
        ("edit_columns", "A:A", "delete"),
        ("edit_rows", "A1", "delete"),
        ("edit_columns", "Z:Z", "insert_before"),
        ("edit_rows", "1:6", "hide"),
        ("edit_rows", "3:3", "move"),
    ] {
        assert!(
            w.agent(
                tool,
                json!({"table": "Revenue", "range": range, "action": action})
            )
            .is_err(),
            "{tool} {range} {action}"
        );
        assert!(before.same(&w.rt.state.project().tables[0]));
    }
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "footer", "action": "delete"}),
    )
    .unwrap();
    assert!(!w.rt.state.project().tables[0].footer);
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "header", "action": "delete"}),
    )
    .unwrap();
    assert!(!w.rt.state.project().tables[0].sheet.header);
    w.agent(
        "edit_columns",
        json!({"table": "Revenue", "range": "header", "action": "delete"}),
    )
    .unwrap();
    assert!(!w.rt.state.project().tables[0].header_col);
}

#[test]
fn mcp_mc1_hides_shows_only_requested_ranges_and_waits_for_drags() {
    let mut w = Window::open();
    let place = history::Place::of(w.rt.state.project());
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "3:4", "action": "hide"}),
    )
    .unwrap();
    assert!(place == history::Place::of(w.rt.state.project()));
    w.agent(
        "edit_rows",
        json!({"table": "Revenue", "range": "3:3", "action": "show"}),
    )
    .unwrap();
    assert!(!w.rt.state.project().tables[0].hidden_rows.contains(&2));
    assert!(w.rt.state.project().tables[0].hidden_rows.contains(&3));
    let moment = w.rt.state.project().results.moment();
    assert!(
        w.agent(
            "edit_rows",
            json!({"table": "Revenue", "range": "3:3", "action": "show"})
        )
        .is_err()
    );
    assert_eq!(w.rt.state.project().results.moment(), moment);
    let (x, y) = w.at("table-0-B2");
    w.rt.pointer_down(x, y);
    assert!(
        w.agent(
            "edit_columns",
            json!({"table": "Revenue", "range": "C:C", "action": "hide"})
        )
        .is_err()
    );
    w.rt.pointer_up(x, y);
    w.agent(
        "edit_columns",
        json!({"table": "Revenue", "range": "C:C", "action": "hide"}),
    )
    .unwrap();
    assert!(w.rt.state.project().tables[0].hidden_cols.contains(&2));
    w.agent(
        "edit_columns",
        json!({"table": "Revenue", "range": "C:C", "action": "show"}),
    )
    .unwrap();
    assert!(!w.rt.state.project().tables[0].hidden_cols.contains(&2));
}

#[test]
fn numeral_system_formats_validate_agent_options_and_keep_numeric_replies() {
    let mut w = Window::open();
    w.agent(
        "write_cells",
        json!({"table":"Revenue","start":"B2","rows":[[35]]}),
    )
    .unwrap();
    w.agent(
        "format_cells",
        json!({"table":"Revenue","range":"B2","format":"Numeral System","base":36,"places":3}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().results.display(0, B2), "00Z");
    let before = w.rt.state.project().tables[0].sheet.style(B2);
    for fields in [
        json!({"format":"Number","base":16}),
        json!({"format":"Numeral System","base":1}),
        json!({"format":"Numeral System","places":65}),
        json!({"format":"Numeral System","base":3,"negative":"Two’s Complement"}),
        json!({"format":"Numeral System","decimals":2}),
        json!({"format":{"Custom":"[base:16:4:minus]0"},"decimals":2}),
        json!({"decimals":2}),
        json!({"format":"Numeral System","base":null}),
        json!({"format":"Numeral System","places":null}),
    ] {
        let mut args = json!({"table":"Revenue","range":"B2"});
        args.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        assert!(w.agent("format_cells", args).is_err());
        assert_eq!(w.rt.state.project().tables[0].sheet.style(B2), before);
    }
    let read = w
        .agent(
            "read_table",
            json!({"table":"Revenue","range":"B2","plain":true,"styles":true}),
        )
        .unwrap();
    assert_eq!(read["rows"], json!([[35]]));
    assert!(read.to_string().contains("[base:36:3:minus]0"));
}

#[test]
fn tb4a_agents_read_stepper_numbers_and_keep_controls_when_changing_the_look() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("7\n");
    w.rt.click("table-0-B2");
    w.act("stepper");
    let args = json!({"table": "Revenue", "range": "B2", "plain": true, "styles": true});
    let read = w.agent("read_table", args).unwrap();
    assert_eq!(read["rows"][0][0], 7);
    assert_eq!(read["styles"]["B2"]["control"]["kind"], "Stepper");
    let args = json!({"table": "Revenue", "range": "B2", "clear": true, "bold": true});
    w.agent("format_cells", args).unwrap();
    let style = w.rt.state.project().tables[0].sheet.style(B2);
    assert!(style.control.is_some());
    let args = json!({"table": "Revenue", "range": "B2", "format": "Text"});
    assert!(w.agent("format_cells", args).is_err());
    let args = json!({"table": "Revenue", "range": "B2", "control": null, "bold": false});
    assert!(w.agent("format_cells", args).is_err());
    assert_eq!(w.rt.state.project().results.value(0, B2), Value::Num(7.0));
}

#[test]
fn mcp_f1_controls_are_not_offered_and_existing_controls_keep_their_format() {
    let mut w = Window::open();
    let before = w.rt.state.project().tables[0].clone();
    for format in [
        json!("Checkbox"),
        json!("Rating"),
        json!("Star Rating"),
        json!("Pop-Up Menu"),
        json!({"Menu": "Open\nDone"}),
        json!({"Menu": ""}),
    ] {
        let args = json!({"table": "Revenue", "range": "B2", "format": format, "bold": true});
        assert!(
            w.agent("format_cells", args)
                .unwrap_err()
                .contains("Checkbox")
        );
        assert!(before.same(&w.rt.state.project().tables[0]));
    }
    for format in [
        Format::Checkbox,
        Format::Rating,
        Format::Menu(Pattern::new("Open\nDone")),
    ] {
        w.rt.update(|s, tx| {
            s.project_mut().active = (0, B2);
            s.restyle(
                |style| {
                    style.format = format;
                    style.italic = true;
                },
                tx,
            );
        });
        w.agent(
            "format_cells",
            json!({"table": "Revenue", "range": "B2", "bold": true}),
        )
        .unwrap();
        w.agent(
            "format_cells",
            json!({"table": "Revenue", "range": "B2", "clear": true, "color": "Green"}),
        )
        .unwrap();
        let style = w.rt.state.project().tables[0].sheet.style(B2);
        assert_eq!(style.format, format);
        assert!(!style.bold && !style.italic);
        assert_eq!(style.color, Some(Tint::Green));
        assert!(
            w.agent(
                "format_cells",
                json!({"table": "Revenue", "range": "B2", "format": "Number"})
            )
            .is_err()
        );
    }
}

fn literal_table(w: &mut Window, values: &[&str]) {
    let rows: Vec<_> = values.iter().map(|s| format!("'{s}")).collect();
    let args = json!({"name": "Words", "header_row": false, "rows": [rows, ["Other", ""]]});
    w.agent("create_table", args).unwrap();
    let args = json!({"table": "Words", "range": "1:1", "format": "Text"});
    w.agent("format_cells", args).unwrap();
}

#[test]
fn mcp_f1_text_cannot_disable_formulas_or_blank_explicit_empty_text() {
    let mut w = Window::open();
    let before = w.rt.state.project().tables[0].clone();
    for range in ["D2", "B2"] {
        let text = json!({"table": "Revenue", "range": range, "format": "Text"});
        assert!(w.agent("format_cells", text).is_err());
        assert!(before.same(&w.rt.state.project().tables[0]));
    }
    w.agent(
        "create_table",
        json!({"name": "Empty", "header_row": false, "rows": [["'"], ["TRUE"]]}),
    )
    .unwrap();
    let before = w.rt.state.project().tables[2].clone();
    for range in ["A1", "A2"] {
        let text = json!({"table": "Empty", "range": range, "format": "Text"});
        assert!(w.agent("format_cells", text).is_err());
        assert!(before.same(&w.rt.state.project().tables[2]));
    }
}

#[test]
fn mcp_f1_copying_explicit_formats_keeps_literal_values() {
    for format in [None, Some(json!("Currency"))] {
        let mut w = Window::open();
        literal_table(&mut w, &["007", "=1+1"]);
        let mut args = json!({"table": "Words", "range": "A1:B1", "clear": true, "bold": true});
        if let Some(format) = format {
            args["format"] = format;
        }
        w.agent("format_cells", args).unwrap();
        let read = w
            .agent(
                "read_table",
                json!({"table": "Words", "range": "A1:B1", "plain": true}),
            )
            .unwrap();
        assert_eq!(read["rows"][0], json!(["007", "=1+1"]));
        w.shortcut('z');
        assert_eq!(
            w.rt.state.project().tables[2].sheet.input(Pos::new(1, 0)),
            "=1+1"
        );
    }
}

#[test]
fn mcp_f1_number_text_round_trips_do_not_accumulate_apostrophes() {
    let mut w = Window::open();
    literal_table(&mut w, &["007", "=1+1", "'007"]);
    let text = json!({"table": "Words", "range": "A1:C1", "format": "Text"});
    for _ in 0..3 {
        let number = json!({"table": "Words", "range": "A1:C1", "format": "Number"});
        w.agent("format_cells", number).unwrap();
        w.agent("format_cells", text.clone()).unwrap();
        let read = w
            .agent(
                "read_table",
                json!({"table": "Words", "range": "A1:C1", "plain": true}),
            )
            .unwrap();
        assert_eq!(read["rows"][0], json!(["007", "=1+1", "'007"]));
    }
}

#[test]
fn mcp_f1_selection_visibility_and_manual_hides_cannot_be_lost() {
    for (rows, header, active, far, range, manual) in [
        (json!([["$5"], ["$7"]]), false, 0, None, "A1", false),
        (
            json!([["$5"], ["$5"], ["$5"]]),
            false,
            0,
            Some(2),
            "A2",
            false,
        ),
        (json!([["Amount"], ["$5"]]), true, 1, None, "A2", true),
    ] {
        let mut w = Window::open();
        w.agent(
            "create_table",
            json!({"name": "Rows", "header_row": header, "rows": rows}),
        )
        .unwrap();
        w.rt.update(|s, _| {
            let p = s.project_mut();
            if !manual {
                p.active = (2, Pos::new(0, active));
                p.far = far.map(|row| Pos::new(0, row));
            }
            if manual {
                p.tables[2].hidden_rows.insert(0);
            }
            p.keep_rows(2, 0, Some(filters::Keep::only("$5.00".into())));
        });
        let before = w.rt.state.project().tables[2].clone();
        let place = history::Place::of(w.rt.state.project());
        let args =
            json!({"table": "Rows", "range": range, "format": "Currency", "currency": "EUR"});
        assert!(w.agent("format_cells", args).is_err());
        assert!(before.same(&w.rt.state.project().tables[2]));
        assert!(place == history::Place::of(w.rt.state.project()));
        w.agent(
            "format_cells",
            json!({"table": "Rows", "range": range, "bold": true}),
        )
        .unwrap();
        assert!(place == history::Place::of(w.rt.state.project()));
    }
}

#[test]
fn mcp_f1_null_format_cannot_clear_literal_text() {
    let mut w = Window::open();
    literal_table(&mut w, &["=1+1"]);
    let before = w.rt.state.project().tables[2].clone();
    let args = json!({"table": "Words", "range": "A1", "format": null, "clear": true});
    assert!(w.agent("format_cells", args).is_err());
    assert!(before.same(&w.rt.state.project().tables[2]));
}

#[test]
fn fa5_pivot_option_errors_name_the_place_and_allowed_choices() {
    let mut w = Window::open();
    for (fields, place, allowed) in [
        (
            json!({"values":[{"column":"Sales","how":"minimum"}]}),
            "values[0].how",
            "min",
        ),
        (
            json!({"rows":[{"column":"Channel","every":"fortnight"}]}),
            "rows[0].every",
            "month",
        ),
        (
            json!({"values":[{"column":"Sales","how":"sum","show_as":"share"}]}),
            "values[0].show_as",
            "grand_total",
        ),
        (
            json!({"layout":{"grand_totals":[true]}}),
            "layout.grand_totals",
            "2",
        ),
        (
            json!({"filter":{"Sales":{"Rule":["Wrong",["1"]]}}}),
            "filter.Sales.Rule[0]",
            "More",
        ),
        (
            json!({"rows":["Channel"],"filter":{"Channel":{"Rule":["Is",["Online","Retail"]]}}}),
            "filter.Channel.Rule[1]",
            "Values",
        ),
        (
            json!({"filter":{"Sales":{"Bogus":["1"]}}}),
            "filter.Sales",
            "Without",
        ),
    ] {
        let mut args = fields;
        args["table"] = json!("Revenue");
        let error = w.agent("summarize_table", args).unwrap_err();
        assert!(error.contains(place) && error.contains(allowed), "{error}");
    }
}

#[test]
fn fa5_unknown_colors_offer_short_nearby_choices() {
    let mut w = Window::open();
    let error = w
        .agent(
            "format_cells",
            json!({"table":"Revenue","range":"B2","fill":"Bleu"}),
        )
        .unwrap_err();
    assert!(
        error.contains("Blue") && error.contains("Try") && error.len() < 250,
        "{error}"
    );
    // Only its case isn't a reason to ask again.
    let look = json!({"table":"Revenue","range":"B2","fill":"blue","format":"currency"});
    w.agent("format_cells", look).unwrap();
    let style = w.rt.state.project().tables[0].sheet.style(B2);
    assert_eq!(
        (style.fill, style.format),
        (Some(Tint::Blue), Format::Currency)
    );
}

#[test]
fn fa5_charts_refuse_missing_numbers_before_creating_anything() {
    let mut replies = vec![];
    for kind in ["Column", "Bar", "Line", "Area", "Pie", "Donut"] {
        let mut w = Window::open();
        w.with_table(
            "Words",
            &[["Name", "Words"], ["Ali", "Hello"], ["Bo", "Goodbye"]],
        );
        replies.push(w.agent("create_chart", json!({"table":"Words","kind":kind})));
    }
    assert!(replies.iter().all(Result::is_err), "{replies:?}");
}

#[test]
fn fa5_series_is_refused_where_it_has_no_effect() {
    let mut w = Window::open();
    let before = w.agent("list_canvases", json!({})).unwrap();
    let error = w.agent(
        "create_chart",
        json!({"table":"Revenue","kind":"Column","series":"B"}),
    );
    assert!(error.is_err(), "{error:?}");
    assert!(error.unwrap_err().contains("Pie"));
    assert_eq!(w.agent("list_canvases", json!({})).unwrap(), before);
}

#[test]
fn fa5_create_text_accepts_title_and_keeps_conflicts_atomic() {
    let mut w = Window::open();
    let made = w
        .agent("create_text", json!({"title":"Quarterly results"}))
        .unwrap();
    assert_eq!(made["text"], "Quarterly results");
    let before = w.agent("list_canvases", json!({})).unwrap();
    assert!(
        w.agent("create_text", json!({"text":"First","title":"Second"}))
            .unwrap_err()
            .contains("not both")
    );
    assert_eq!(w.agent("list_canvases", json!({})).unwrap(), before);
    w.shortcut('z');
    assert!(w.rt.state.project().charts.is_empty());
}

#[test]
fn fa5_table_widths_name_the_hidden_columns_left_unchanged() {
    let mut w = Window::open();
    let i = w.with_table("Widths", &[["A", "B", "C"], ["1", "2", "3"]]);
    w.agent(
        "edit_columns",
        json!({"table":"Widths","range":"B:B","action":"hide"}),
    )
    .unwrap();
    let before = w.rt.state.project().tables[i].clone();
    let reply = w
        .agent(
            "format_table",
            json!({"table":"Widths","widths":{"A":180,"B":200}}),
        )
        .unwrap();
    assert_eq!(reply["hidden_columns"], json!(["B"]));
    assert_eq!(
        w.rt.state.project().tables[i].sheet.width(1),
        before.sheet.width(1)
    );
    w.shortcut('z');
    assert!(before.same(&w.rt.state.project().tables[i]));
    let error = w
        .agent("format_table", json!({"table":"Widths","widths":{"B":200}}))
        .unwrap_err();
    assert!(error.contains("B") && error.contains("hidden"), "{error}");
}

#[test]
fn mcp_fa2_summaries_refuse_ambiguous_headings() {
    let mut w = Window::open();
    w.with_table(
        "Letters",
        &[
            ["Kind", "Amount", "B", "Cost"],
            ["Tea", "2", "30", "1"],
            ["Milk", "1", "50", "2"],
            ["Rice", "3", "20", "3"],
        ],
    );
    let replies: Vec<_> = [
        json!({"rows": ["B"]}),
        json!({"columns": ["B"]}),
        json!({"values": [{"column": "B", "how": "sum"}]}),
        json!({"rows": ["Kind"], "filter": {"B": {"Values": ["30"]}}}),
    ]
    .into_iter()
    .map(|mut args| {
        args["table"] = json!("Letters");
        w.agent("summarize_table", args)
    })
    .collect();
    assert!(replies.iter().all(Result::is_err), "{replies:?}");
    for reply in replies {
        assert!(reply.unwrap_err().contains("column:B"));
    }
}

#[test]
fn mcp_fa2_sort_refuses_an_ambiguous_column_before_changing_rows() {
    let mut w = Window::open();
    let i = w.with_table(
        "Letters",
        &[
            ["Kind", "Amount", "B"],
            ["Tea", "2", "30"],
            ["Milk", "1", "50"],
        ],
    );
    let before = w.rt.state.project().tables[i].clone();
    let reply = w.agent(
        "sort_table",
        json!({"table": "Letters", "by": [{"column": "B"}]}),
    );
    assert!(reply.is_err(), "{reply:?}");
    assert!(reply.unwrap_err().contains("column:B"));
    assert!(before.same(&w.rt.state.project().tables[i]));
}

#[test]
fn mcp_fa2_filter_refuses_an_ambiguous_column_before_hiding_rows() {
    let mut w = Window::open();
    let i = w.with_table(
        "Letters",
        &[
            ["Kind", "Amount", "B"],
            ["Tea", "2", "30"],
            ["Milk", "1", "50"],
        ],
    );
    let before = w.rt.state.project().tables[i].clone();
    let reply = w.agent(
        "filter_table",
        json!({"table": "Letters", "filters": [{"column": "B", "values": ["2"]}]}),
    );
    assert!(reply.is_err(), "{reply:?}");
    assert!(reply.unwrap_err().contains("column:B"));
    assert!(before.same(&w.rt.state.project().tables[i]));
}

#[test]
fn mcp_fa2_explicit_columns_and_unique_headings_choose_the_requested_data() {
    for column in ["column:b", " Amount "] {
        let mut w = Window::open();
        let i = w.with_table(
            "Letters",
            &[
                ["Kind", "Amount", "B"],
                ["Tea", "2", "30"],
                ["Milk", "1", "50"],
            ],
        );
        let before = w.rt.state.project().tables[i].clone();
        let summary = w.agent("summarize_table", json!({"table": "Letters", "values": [{"column": column, "how": "sum"}], "plain": true})).unwrap();
        assert_eq!(summary["rows"][1][1], json!(3));
        let sorted = w
            .agent(
                "sort_table",
                json!({"table": "Letters", "by": [{"column": column}]}),
            )
            .unwrap();
        assert_eq!(sorted["by"][0]["column"], "B");
        assert_eq!(w.input(i, 0, 1), "Milk");
        w.shortcut('z');
        assert!(before.same(&w.rt.state.project().tables[i]));
        let filtered = w
            .agent(
                "filter_table",
                json!({"table": "Letters", "filters": [{"column": column, "values": ["2"]}]}),
            )
            .unwrap();
        assert_eq!(filtered["visible_rows"], json!([1, 2]));
        w.shortcut('z');
        assert!(before.same(&w.rt.state.project().tables[i]));
        let duplicate = w.agent(
            "sort_table",
            json!({"table": "Letters", "by": [{"column": "column:B"}, {"column": "Amount"}]}),
        );
        assert!(duplicate.unwrap_err().contains("only once"));
        let pie = w
            .agent(
                "create_chart",
                json!({"table": "Letters", "kind": "Pie", "series": "column:B"}),
            )
            .unwrap();
        assert_eq!(pie["series"], "column:B");
    }
}

#[test]
fn mcp_fa2_table_widths_use_the_same_column_rule() {
    let mut w = Window::open();
    let i = w.with_table("Letters", &[["Kind", "Amount", "B"], ["Tea", "2", "30"]]);
    let before = w.rt.state.project().tables[i].clone();
    let bad = w.agent(
        "format_table",
        json!({"table": "Letters", "widths": {"B": 180}}),
    );
    assert!(bad.is_err(), "{bad:?}");
    assert!(before.same(&w.rt.state.project().tables[i]));
    w.agent(
        "format_table",
        json!({"table": "Letters", "widths": {"column:B": 180}}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().tables[i].sheet.width(1), 180.0);
    w.shortcut('z');
    assert!(before.same(&w.rt.state.project().tables[i]));
    let duplicate = w.agent(
        "format_table",
        json!({"table": "Letters", "widths": {"column:B": 180, "Amount": 190}}),
    );
    assert!(duplicate.unwrap_err().contains("one width"));
}

#[test]
fn mcp_fa2_summary_filters_reject_aliases_without_restricting_measures() {
    let mut w = Window::open();
    w.with_table("Orders", &[["Kind", "Amount"], ["Tea", "1"], ["Milk", "2"]]);
    let args = json!({"table": "Orders", "rows": ["Kind"], "filter": {
        "Amount": {"Values": ["1"]}, "column:b": {"Values": ["2"]}
    }});
    let bad = w.agent("summarize_table", args);
    assert!(bad.is_err(), "{bad:?}");
    assert!(bad.unwrap_err().contains("only once"));
    let good = w.agent("summarize_table", json!({"table": "Orders", "plain": true,
        "values": [{"column": "Amount", "how": "sum"}, {"column": "column:b", "how": "count"}]
    })).unwrap();
    assert_eq!(good["rows"][1], json!(["Grand Total", 3, 2]));
}

#[test]
fn mcp_fa2_returned_multiline_headings_can_be_reused() {
    let mut w = Window::open();
    let i = w.with_table(
        "Orders",
        &[["Kind", "Order\nTotal"], ["Tea", "2"], ["Milk", "1"]],
    );
    let read = w
        .agent(
            "read_table",
            json!({"table": "Orders", "range": "B2:B3", "plain": true}),
        )
        .unwrap();
    let column = read["range_headings"][0].clone();
    let summary = w
        .agent(
            "summarize_table",
            json!({"table": "Orders", "plain": true,
                "values": [{"column": column, "how": "sum"}]
            }),
        )
        .unwrap();
    assert_eq!(summary["rows"][1][1], json!(3));
    w.agent(
        "sort_table",
        json!({"table": "Orders", "by": [{"column": column}]}),
    )
    .unwrap();
    assert_eq!(w.input(i, 0, 1), "Milk");
}

#[test]
fn mcp_fa2_partial_reads_report_headings_for_the_returned_columns() {
    let mut w = Window::open();
    let i = w.with_table(
        "Letters",
        &[
            ["Kind", "Amount", "B", "Cost"],
            ["Tea", "2", "30", "1"],
            ["Milk", "1", "50", "2"],
            ["Rice", "3", "20", "3"],
        ],
    );
    w.rt.update(|s, _| {
        s.project_mut().tables[i].hidden_cols.insert(3);
    });
    for mode in [json!({}), json!({"plain": true}), json!({"exact": true})] {
        let mut args = mode;
        args["table"] = json!("Letters");
        args["range"] = json!("D2:D4");
        let read = w.agent("read_table", args).unwrap();
        assert_eq!(read["headings"], json!(["Kind", "Amount", "B", "Cost"]));
        assert_eq!(read["range_headings"], json!(["Cost"]));
        assert_eq!(read["rows"].as_array().unwrap().len(), 3);
        assert_eq!(read["hidden_columns"], json!(["D"]));
    }
    let read = w
        .agent(
            "read_table",
            json!({"table": "Letters", "range": "C2:D4", "plain": true}),
        )
        .unwrap();
    assert_eq!(read["range_headings"], json!(["B", "Cost"]));
    assert_eq!(read["rows"], json!([[30, 1], [50, 2], [20, 3]]));
}

#[test]
fn mcp_c1_reported_series_round_trips_and_ambiguous_letters_are_rejected() {
    let mut w = Window::open();
    w.agent("create_table", json!({"name": "Letters", "rows": [["Category", "A", "B"], ["One", 1, 20], ["Two", 2, 30]]})).unwrap();
    let pie = w
        .agent("create_chart", json!({"table": "Letters", "kind": "Pie"}))
        .unwrap();
    assert_eq!(pie["series"], "column:B");
    let donut = w
        .agent(
            "change_chart",
            json!({"chart": pie["id"], "kind": "Donut", "series": pie["series"]}),
        )
        .unwrap();
    assert_eq!(donut["series"], pie["series"]);
    let before = w.agent("list_canvases", json!({})).unwrap();
    assert!(
        w.agent("change_chart", json!({"chart": pie["id"], "series": "B"}))
            .is_err()
    );
    assert_eq!(w.agent("list_canvases", json!({})).unwrap(), before);
}

#[test]
fn mcp_c2_default_size_is_a_no_op_and_keeps_redo() {
    let mut w = Window::open();
    let text = w.agent("create_text", json!({"text": "Note"})).unwrap();
    w.rt.update(|s, tx| {
        s.select_chart(0, tx);
        s.format("size:13", tx);
    });
    assert_eq!(w.rt.state.project().charts[0].style.size, None);
    w.agent(
        "change_text",
        json!({"text_box": text["id"], "text": "Edited"}),
    )
    .unwrap();
    w.shortcut('z');
    assert!(
        w.agent("change_text", json!({"text_box": text["id"], "size": 13}))
            .is_err()
    );
    w.rt.update(|s, tx| s.act("redo", tx));
    assert_eq!(
        w.rt.state.project().charts[0].title.as_deref(),
        Some("Edited")
    );
}

#[test]
fn mcp_c2_adds_and_edits_words_without_changing_the_persons_place() {
    let mut w = Window::open();
    let place = history::Place::of(w.rt.state.project());
    let view = (w.rt.state.project().pan.get(), w.rt.state.inspector);
    let made = w
        .agent(
            "create_text",
            json!({"text": "Revenue", "size": 28, "bold": true}),
        )
        .unwrap();
    let height = w.rt.state.project().charts[0].size[1];
    let edited = w
        .agent(
            "change_text",
            json!({"text_box": made["id"], "text": "Sales", "size": 36}),
        )
        .unwrap();
    assert_eq!(edited["id"], made["id"]);
    let p = w.rt.state.project();
    let c = &p.charts[0];
    assert!(c.kind == charts::ChartKind::Text && c.unlinked && c.style.bold);
    assert_eq!(c.title.as_deref(), Some("Sales"));
    assert!(c.size[1] > height);
    assert!(place == history::Place::of(p));
    assert_eq!((p.pan.get(), w.rt.state.inspector), view);
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().charts[0].title.as_deref(),
        Some("Revenue")
    );
    w.shortcut('z');
    assert!(w.rt.state.project().charts.is_empty());
}

#[test]
fn mcp_c2_text_boxes_save_duplicate_and_work_with_the_keyboard() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let made = w
        .agent("create_text", json!({"text": "Heading", "size": 24}))
        .unwrap();
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    let list = w.agent("list_canvases", json!({})).unwrap();
    assert_eq!(list["canvases"][0]["objects"][0]["id"], made["id"]);
    let active = w.rt.state.project().active;
    w.rt.update(|s, tx| s.select_chart(0, tx));
    let at = w.rt.state.project().charts[0].position.get();
    w.press(Key::Right);
    assert_eq!(
        w.rt.state.project().charts[0].position.get(),
        [at[0] + 1.0, at[1]]
    );
    w.press(Key::Enter);
    w.keys("Edited");
    w.press(Key::Escape);
    assert_eq!(
        w.rt.state.project().charts[0].title.as_deref(),
        Some("Edited")
    );
    w.rt.update(|s, tx| s.duplicate_objects(tx));
    let list = w.agent("list_canvases", json!({})).unwrap();
    assert_ne!(list["canvases"][0]["objects"][1]["id"], made["id"]);
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().active, active);
    w.rt.frame(1.0);
    assert!(!w.rt.state.save_status().2);
}

#[test]
fn mcp_c2_wrong_kinds_conflicting_words_and_busy_drafts_are_errors() {
    let mut w = Window::open();
    let text = w.agent("create_text", json!({"text": "Note"})).unwrap();
    let chart = w
        .agent("create_chart", json!({"table": "Revenue"}))
        .unwrap();
    let args = json!({"text_box": chart["id"], "text": "Wrong"});
    assert!(
        w.agent("change_text", args)
            .unwrap_err()
            .contains("change_chart")
    );
    let args = json!({"chart": text["id"], "title": "Wrong"});
    assert!(
        w.agent("change_chart", args)
            .unwrap_err()
            .contains("change_text")
    );
    let before = w.agent("list_canvases", json!({})).unwrap();
    let cases = json!([
        {"text_box": text["id"], "title": "One", "text": "Two"},
        {"text_box": text["id"], "text": null, "bold": true},
        {"text_box": text["id"], "title": null, "size": 28},
        {"text_box": text["id"], "size": null, "text": "Changed"},
        {"text_box": text["id"], "size": 0}, {"text_box": "missing", "text": "Wrong"},
        {"text_box": text["id"]}, {"text_box": text["id"], "color": "Green"}
    ]);
    for args in cases.as_array().unwrap() {
        assert!(w.agent("change_text", args.clone()).is_err());
        assert_eq!(w.agent("list_canvases", json!({})).unwrap(), before);
    }
    w.rt.update(|s, tx| s.select_chart(0, tx));
    w.press(Key::Enter);
    w.keys("Draft");
    let args = json!({"text_box": text["id"], "text": "Lost"});
    assert!(w.agent("change_text", args).is_err());
    assert_eq!(w.rt.state.wording.as_ref().unwrap().text.text, "Draft");
}

#[test]
fn mcp_c1_charts_are_linked_and_edit_without_moving_the_person() {
    let mut w = Window::open();
    let place = history::Place::of(w.rt.state.project());
    let view = (w.rt.state.project().pan.get(), w.rt.state.inspector);
    for kind in ["Column", "Bar", "Line", "Area", "Pie", "Donut"] {
        w.agent("create_chart", json!({"table": "Revenue", "kind": kind}))
            .unwrap();
        w.shortcut('z');
    }
    let made = w
        .agent("create_chart", json!({"table": "Revenue"}))
        .unwrap();
    assert_eq!(made["range"], "A1:D5");
    assert_eq!(made["table"], json!(w.rt.state.project().tables[0].id));
    let edit = json!({"chart": made["id"], "kind": "Bar", "title": "Margin",
        "range": "A1:D4", "stacked": true, "values": true, "legend": false});
    w.agent("change_chart", edit).unwrap();
    let p = w.rt.state.project();
    let c = &p.charts[0];
    assert!(c.kind == charts::ChartKind::Bar && c.stacked && c.values && !c.legend);
    assert_eq!(c.series, None);
    assert!(place == history::Place::of(p));
    assert_eq!((p.pan.get(), w.rt.state.inspector), view);
    assert!(w.cli(&["list"], None).unwrap().contains("Chart: Margin"));
    w.shortcut('z');
    assert!(w.rt.state.project().charts[0].kind == charts::ChartKind::Column);
    w.shortcut('z');
    assert!(w.rt.state.project().charts.is_empty());
}

#[test]
fn fa5_title_edits_leave_deleted_sources_but_kind_changes_need_data() {
    let mut w = Window::open();
    let made = w
        .agent("create_chart", json!({"table": "Revenue"}))
        .unwrap();
    w.rt.click("table-0-title");
    w.rt.update(|s, tx| s.act("delete", tx));
    w.agent(
        "change_chart",
        json!({"chart": made["id"], "title": "Kept"}),
    )
    .unwrap();
    assert!(w.rt.state.project().charts[0].unlinked);
    assert!(
        w.agent("change_chart", json!({"chart":made["id"],"kind":"Pie"}))
            .unwrap_err()
            .contains("table")
    );
    assert!(
        w.agent("change_chart", json!({"chart": made["id"], "range": "A1"}))
            .is_err()
    );
    w.agent(
        "change_chart",
        json!({"chart": made["id"], "table": "Summary"}),
    )
    .unwrap();
    assert!(!w.rt.state.project().charts[0].unlinked);
    let mut w = Window::open();
    w.rt.update(|s, tx| s.act("add-pivot", tx));
    let p = w.rt.state.project_mut();
    let i = p.tables.len() - 1;
    let range = Rect::new(Pos::new(0, 0), Pos::new(p.tables[i].cols - 1, 1));
    assert!(p.tables[i].pivot.is_some() && range.rows() < p.tables[i].rows);
    p.charts.push(charts::Chart::new(i, range, [0.0; 2]));
    let list = w.agent("list_canvases", json!({})).unwrap();
    let id = &list["canvases"][0]["objects"][0]["id"];
    w.agent("change_chart", json!({"chart": id, "title": "Partial"}))
        .unwrap();
    assert_eq!(w.rt.state.project().charts[0].whole, [false; 2]);
}

#[test]
fn mcp_c1_lists_titles_and_visible_series_and_saves_object_ids() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.agent(
        "create_chart",
        json!({"table": "Revenue", "kind": "Pie", "series": "B"}),
    )
    .unwrap();
    w.rt.update(|s, tx| s.add_text(tx));
    w.keys("Note");
    w.press(Key::Escape);
    w.rt.state.project_mut().tables[0].hidden_cols.insert(1);
    let list = w.agent("list_canvases", json!({})).unwrap();
    assert_eq!(list["canvases"][0]["charts"], json!(["Revenue"]));
    let objects = list["canvases"][0]["objects"].clone();
    assert_eq!(objects[0]["series"], "C");
    assert_eq!(objects[1]["text"], "Note");
    assert!(!w.cli(&["list"], None).unwrap().contains("Chart: Note"));
    assert!(
        w.agent(
            "change_chart",
            json!({"chart": objects[1]["id"], "title": "Wrong"})
        )
        .is_err()
    );
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(
        w.agent("list_canvases", json!({})).unwrap()["canvases"][0]["objects"],
        objects
    );
    w.menu("project-0", "duplicate");
    let list = w.agent("list_canvases", json!({})).unwrap();
    for i in 0..2 {
        assert_ne!(list["canvases"][1]["objects"][i]["id"], objects[i]["id"]);
    }
    w.rt.frame(1.0);
    assert!(!w.rt.state.save_status().2);
}

#[test]
fn mcp_c1_bad_requests_do_nothing_and_ids_are_repaired_at_open() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let made = w
        .agent("create_chart", json!({"table": "Revenue"}))
        .unwrap();
    let before = w.agent("list_canvases", json!({})).unwrap();
    let cases = json!([
        ["create_chart", {"table": "Revenue", "kind": "Scatter"}],
        ["create_chart", {"table": "Revenue", "range": "A1:D99"}],
        ["create_chart", {"table": "Revenue", "series": "Z"}],
        ["create_chart", {"table": "Revenue", "title": null, "values": true}],
        ["create_chart", {"table": "Revenue", "kind": "Pie", "legend": false}],
        ["create_chart", {"table": "Revenue", "kind": "Donut", "values": true}],
        ["create_chart", {"table": "Revenue", "kind": "Line", "stacked": true}],
        ["change_chart", {"chart": "missing", "title": "Wrong"}],
        ["change_chart", {"chart": made["id"], "range": "bad", "title": "Wrong"}]
    ]);
    for case in cases.as_array().unwrap() {
        assert!(w.agent(case[0].as_str().unwrap(), case[1].clone()).is_err());
        assert_eq!(w.agent("list_canvases", json!({})).unwrap(), before);
    }
    let pie = w
        .agent("create_chart", json!({"table": "Revenue", "kind": "Pie"}))
        .unwrap();
    assert!(
        pie.get("legend").is_none() && pie.get("values").is_none() && pie.get("stacked").is_none()
    );
    w.shortcut('z');
    w.agent("create_chart", json!({"table": "Summary"}))
        .unwrap();
    w.rt.frame(1.0);
    drop(w);
    let original: Json = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    for bad in [
        json!(null),
        json!("broken"),
        json!(42),
        original["projects"][0]["charts"][1]["id"].clone(),
    ] {
        let mut data = original.clone();
        data["projects"][0]["charts"][0]["id"] = bad;
        std::fs::write(file.path(), data.to_string()).unwrap();
        let s = Canvas::open(file.path()).unwrap();
        let saved: Json = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
        let id = saved["projects"][0]["charts"][0]["id"].clone();
        assert!(
            !uuid::Uuid::parse_str(id.as_str().unwrap())
                .unwrap()
                .is_nil()
        );
        assert_ne!(id, saved["projects"][0]["charts"][1]["id"]);
        drop(s);
        assert_eq!(
            file.open().agent("list_canvases", json!({})).unwrap()["canvases"][0]["objects"][0]["id"],
            id
        );
    }
    let mut old = original;
    old["version"] = json!(persistence::VERSION - 1);
    for c in old["projects"][0]["charts"].as_array_mut().unwrap() {
        c.as_object_mut().unwrap().remove("id");
    }
    std::fs::write(file.path(), old.to_string()).unwrap();
    drop(Canvas::open(file.path()).unwrap());
    let saved: Json = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    assert_eq!(saved["version"], persistence::VERSION);
    assert!(saved["projects"][0]["charts"][0]["id"].is_string());
}

#[test]
fn mcp_f2_names_settings_widths_are_saved_and_one_undo() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let before = w.rt.state.project().tables[0].clone();
    let args = json!({"table": "Revenue", "name": "Net sales", "header_row": false,
        "header_column": true, "footer_row": true, "alternating_rows": true, "grid_lines": false,
        "color": "Teal", "widths": {"A": 180, "C": "fit"}, "freeze_row": true, "freeze_column": true});
    w.agent("format_table", args).unwrap();
    let p = w.rt.state.project();
    let t = &p.tables[0];
    assert!(t.header_col && t.footer && t.banded && t.freeze_row && t.freeze_col);
    assert!(!t.sheet.header && !t.gridlines && t.tint == Tint::Teal);
    assert_eq!(t.sheet.width(0), 180.0);
    assert_eq!(
        t.sheet.width(2),
        crate::engine::sheet::column_width(p.fitted_width(0, 2))
    );
    assert_eq!(p.tables[1].sheet.input(B2), "=SUM('Net sales'::B2:B5)");
    let saved = t.clone();
    w.shortcut('z');
    assert!(before.same(&w.rt.state.project().tables[0]));
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
    w.rt.update(|s, tx| s.act("redo", tx));
    w.rt.frame(1.0);
    drop(w);
    assert!(saved.same(&file.open().rt.state.project().tables[0]));
}

#[test]
fn mcp_f2_bad_names_aliases_short_footers_and_no_ops_are_atomic() {
    let mut w = Window::open();
    let before = w.rt.state.project().tables[0].clone();
    let moment = w.rt.state.project().results.moment();
    let cases = json!([
        {}, {"name": " Revenue ", "widths": {"A": 104}}, {"name": "summary"},
        {"name": null, "widths": {"A": 180}},
        {"name": "New", "widths": {"A": 180, "a": 200}}, {"widths": {"Z": 180}},
        {"widths": {"A": 801}}, {"color": "Chartreuse"}, {"header_rows": 2}
    ]);
    for fields in cases.as_array().unwrap() {
        let mut args = json!({"table": "Revenue"});
        args.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        assert!(w.agent("format_table", args).is_err());
        assert!(before.same(&w.rt.state.project().tables[0]));
        assert_eq!(w.rt.state.project().results.moment(), moment);
    }
    w.agent("create_table", json!({"name": "One", "rows": [[1]]}))
        .unwrap();
    let before = w.rt.state.project().tables[2].clone();
    let args = json!({"table": "One", "name": "Changed", "footer_row": true, "color": "Green"});
    assert!(
        w.agent("format_table", args)
            .unwrap_err()
            .contains("two rows")
    );
    assert!(before.same(&w.rt.state.project().tables[2]));
}

#[test]
fn mcp_f1_omitted_precision_survives_repeated_formats() {
    let mut w = Window::open();
    let args = json!({"table": "Revenue", "range": "B2", "format": "Currency", "currency": "EUR", "decimals": 1});
    w.agent("format_cells", args).unwrap();
    let moment = w.rt.state.project().results.moment();
    let args = json!({"table": "Revenue", "range": "B2", "format": "Currency", "currency": "EUR"});
    assert!(w.agent("format_cells", args.clone()).is_err());
    assert_eq!(w.rt.state.project().results.moment(), moment);
    let mut args = args;
    args["bold"] = json!(true);
    w.agent("format_cells", args).unwrap();
    assert_eq!(w.rt.state.project().results.display(0, B2), "€4,800.0");
    w.agent(
        "format_cells",
        json!({"table": "Revenue", "range": "B2", "decimals": null}),
    )
    .unwrap();
    assert_eq!(w.rt.state.project().results.display(0, B2), "€4,800.00");
}

#[test]
fn mcp_f2_keeps_pivot_cells_and_waits_for_drafts() {
    let mut w = Window::open();
    w.rt.update(|s, tx| s.act("add-pivot", tx));
    let p = w.rt.state.project();
    let i = p.tables.len() - 1;
    let before = p.tables[i].clone();
    assert!(before.pivot.is_some());
    let id = before.id;
    let args = json!({"table": id, "name": "Changed", "header_row": false});
    assert!(w.agent("format_table", args).unwrap_err().contains("pivot"));
    assert!(before.same(&w.rt.state.project().tables[i]));
    w.agent(
        "format_table",
        json!({"table": id, "color": "Green", "alternating_rows": true}),
    )
    .unwrap();
    assert!(before.sheet.same(&w.rt.state.project().tables[i].sheet));
    let mut w = Window::open();
    w.rt.click("table-0-rename");
    w.keys("Draft");
    assert!(
        w.agent(
            "format_table",
            json!({"table": "Revenue", "color": "Green"})
        )
        .is_err()
    );
    assert_eq!(w.rt.state.title.text, "Draft");
}

#[test]
fn mcp_f1_copies_raw_styles_and_undoes_multiple_ranges() {
    let mut w = Window::open();
    let place = history::Place::of(w.rt.state.project());
    let pan = w.rt.state.project().pan.get();
    let args = json!({"table": "Revenue", "range": ["B2", "C2"], "format": "Currency",
        "currency": "EUR", "decimals": 1, "bold": true, "italic": true, "underline": true,
        "strike": true, "size": 20, "color": "Green", "fill": "Yellow",
        "align": "Center", "valign": "Top", "wrap": true});
    w.agent("format_cells", args).unwrap();
    let p = w.rt.state.project();
    let original = p.tables[0].sheet.style(B2);
    assert!(
        original.bold && original.italic && original.underline && original.strike && original.wrap
    );
    assert_eq!(p.results.display(0, B2), "€4,800.0");
    assert!(place == history::Place::of(p));
    assert_eq!(p.pan.get(), pan);
    let read = w
        .agent(
            "read_table",
            json!({"table": "Revenue", "range": "B2:D2", "styles": true}),
        )
        .unwrap();
    assert_eq!(read["styles"]["B2"], json!(original));
    assert!(read["styles"].get("D2").is_none());
    let mut copy = read["styles"]["B2"].clone();
    copy["table"] = json!("Summary");
    copy["range"] = json!("B4");
    copy["clear"] = json!(true);
    w.agent("format_cells", copy).unwrap();
    assert_eq!(
        w.rt.state.project().tables[1].sheet.style(Pos::new(1, 3)),
        original
    );
    w.shortcut('z');
    w.shortcut('z');
    for at in [B2, Pos::new(2, 1)] {
        assert!(!w.rt.state.project().tables[0].sheet.style(at).bold);
    }
}

#[test]
fn mcp_f1_number_formats_and_control_looks_survive_reopening() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    literal_table(&mut w, &["007", "=1+1"]);
    w.agent(
        "format_cells",
        json!({"table": "Words", "range": "A1:B1", "format": "Number", "bold": true}),
    )
    .unwrap();
    let args = json!({"table": "Words", "styles": true});
    let read = w.agent("read_table", args.clone()).unwrap();
    assert_eq!(read["rows"][0], json!(["007", "=1+1"]));
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(Pos::new(1, 0)),
        "=1+1"
    );
    w.rt.update(|s, tx| s.act("redo", tx));
    w.rt.update(|s, tx| {
        s.project_mut().active = (2, Pos::new(0, 1));
        s.restyle(
            |style| style.format = Format::Menu(Pattern::new("Other\nUnused")),
            tx,
        );
    });
    w.agent(
        "format_cells",
        json!({"table": "Words", "range": "A2", "clear": true, "italic": true}),
    )
    .unwrap();
    let saved = w.agent("read_table", args.clone()).unwrap();
    assert_eq!(
        saved["styles"]["A2"]["format"],
        json!({"Menu": "Other\nUnused"})
    );
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().agent("read_table", args).unwrap(), saved);
}

#[test]
fn mcp_f1_invalid_styles_no_ops_and_drafts_change_nothing() {
    let mut w = Window::open();
    let before = w.rt.state.project().tables[0].clone();
    let moment = w.rt.state.project().results.moment();
    let cases = json!([
        {"format": "Frog"}, {"color": "Chartreuse"}, {"size": 97}, {"bold": null},
        {"decimals": 11}, {"number_format": "Number"}, {"bold": false},
        {"range": ["B2", "bad"], "bold": true}, {"range": "A1:D99", "bold": true}
    ]);
    for fields in cases.as_array().unwrap() {
        let mut args = json!({"table": "Revenue", "range": "B2"});
        args.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        assert!(w.agent("format_cells", args).is_err());
        assert!(before.same(&w.rt.state.project().tables[0]));
        assert_eq!(w.rt.state.project().results.moment(), moment);
    }
    w.rt.click("table-0-rename");
    w.keys("Draft");
    let edit = json!({"table": "Revenue", "range": "B2", "bold": true});
    assert!(w.agent("format_cells", edit.clone()).is_err());
    assert_eq!(w.rt.state.title.text, "Draft");
    w.press(Key::Escape);
    let (x, y) = w.at("table-0-B2");
    let (a, b) = w.at("table-0-D5");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(a, b);
    assert!(w.agent("format_cells", edit).is_err());
    assert!(
        w.agent(
            "write_cells",
            json!({"table": "Revenue", "start": "B2", "rows": [[1]]})
        )
        .is_err()
    );
    w.rt.pointer_up(a, b);
}

impl Window {
    fn rename_script(&mut self) {
        let (x, y) = self.at("script-title");
        for _ in 0..2 {
            self.rt.pointer_down(x, y);
            self.rt.pointer_up(x, y);
        }
        self.rt.frame(FRAME);
    }

    #[cfg(target_os = "macos")]
    fn finish_script(&mut self) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while self.rt.state.scripts.running() {
            assert!(std::time::Instant::now() < until, "Script did not finish.");
            self.rt.frame(FRAME);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.rt.frame(FRAME);
    }

    #[cfg(target_os = "macos")]
    pub(super) fn saved_script(&mut self, source: &str) -> String {
        self.script_menu("script-new");
        self.shortcut('a');
        self.keys(source);
        let id = self.rt.state.scripts.saved.last().unwrap().id.to_string();
        self.rt.click("script-done");
        id
    }

    fn script_menu(&mut self, id: &str) {
        let item = self
            .rt
            .state
            .menu_items()
            .into_iter()
            .find(|item| item.item_id() == id)
            .unwrap();
        assert!(item.is_enabled());
        self.rt.update(|s, tx| assert!(item.invoke(s, tx)));
        self.rt.frame(FRAME);
    }

    pub(super) fn agent(&mut self, tool: &str, args: Json) -> Result<Json, String> {
        self.caller(tool, args, "Claude")
    }

    fn caller(&mut self, tool: &str, args: Json, client: &str) -> Result<Json, String> {
        let mut reply = Err(String::new());
        self.rt.frame(FRAME);
        self.rt
            .update(|s, tx| reply = agent::call(s, tool, args, Some(client), tx));
        self.rt.frame(FRAME);
        reply
    }

    pub(super) fn cli(
        &mut self,
        args: &[&str],
        input: Option<&str>,
    ) -> Result<String, (i32, String)> {
        let (code, out, err) = self.cli_output(args, input);
        assert!(code == 0 || out.is_empty());
        if code == 0 { Ok(out) } else { Err((code, err)) }
    }

    fn cli_output(&mut self, args: &[&str], input: Option<&str>) -> (i32, String, String) {
        let args = args.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (mut out, mut err) = (vec![], vec![]);
        let code = cli::execute(
            &args,
            || Ok(input.map(str::to_owned)),
            |tool, args| self.caller(tool, args.clone(), "Command Line"),
            &mut out,
            &mut err,
        );
        let out = String::from_utf8(out).unwrap();
        let err = String::from_utf8(err).unwrap();
        (code, out, err)
    }
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_one_step_groups_edits_and_preserves_terminal_output() {
    let mut w = Window::open();
    let source = "const t=canvas.table('Revenue');t.cell('B2').value=7;t.cell('C2').value=9;canvas.addTable('Archive', [['Item'],['Tea']]);print(args[0]);";
    assert_eq!(
        w.cli(&["run", "--one-step", "--eval", source, "March"], None)
            .unwrap(),
        "March\n"
    );
    assert!(w.rt.state.scripts.saved.is_empty());
    assert!(w.rt.state.scripts.editor.is_none());
    w.script_menu("undo");
    assert_eq!(w.input(0, 1, 1), "$4800");
    assert_eq!(w.rt.state.project().tables.len(), 2);
    w.script_menu("redo");
    assert_eq!(w.input(0, 1, 1), "7");
    assert_eq!(w.input(0, 2, 1), "9");
    assert_eq!(w.rt.state.project().tables[2].name, "Archive");
    assert_eq!(
        w.cli(
            &["run", "--one-step", "-", "--one-step"],
            Some("print(args[0]);")
        )
        .unwrap(),
        "--one-step\n"
    );
    let title = w.rt.state.history.title(false).unwrap();
    assert!(title.starts_with("Undo Script"), "{title}");
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_one_step_failure_keeps_the_choice_in_the_app() {
    for keep in [false, true] {
        let mut w = Window::open();
        let source = "canvas.table('Revenue').cell('B2').value=7;\nprint('Before the error');\nthrow new Error('Check the discount');";
        let (code, out, err) = w.cli_output(&["run", "--one-step", "--eval", source], None);
        assert_eq!((code, out.as_str()), (1, "Before the error\n"));
        assert!(
            err.contains("<eval>:3:") && err.contains("Check the discount"),
            "{err}"
        );
        assert!(err.contains("Keep Changes or Undo Changes"));
        assert!(w.rt.state.scripts.choice);
        assert!(w.rt.state.scripts.saved.is_empty());
        w.rt.click("script-done");
        assert!(w.rt.state.scripts.choice);
        w.agent("resolve_script", json!({"keep":keep})).unwrap();
        assert!(!w.rt.state.scripts.choice && w.rt.state.scripts.editor.is_none());
        assert_eq!(w.input(0, 1, 1), if keep { "7" } else { "$4800" });
        if keep {
            w.script_menu("undo");
            assert_eq!(w.input(0, 1, 1), "$4800");
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_one_step_is_opt_in_and_rejects_missing_source() {
    let mut w = Window::open();
    let before = w.input(0, 2, 1).to_owned();
    for args in [
        vec!["run", "--one-step"],
        vec!["run", "--one-step", "--one-step"],
    ] {
        let (code, out, _) = w.cli_output(&args, None);
        assert_eq!((code, out.as_str()), (2, ""));
        assert!(!w.rt.state.history.grouped());
    }
    let source = "const t=canvas.table('Revenue');t.cell('B2').value=7;t.cell('C2').value=9;";
    w.cli(&["run", "--eval", source], None).unwrap();
    w.shortcut('z');
    assert_eq!(w.input(0, 1, 1), "7");
    assert_eq!(w.input(0, 2, 1), before);
    w.shortcut('z');
    assert_eq!(w.input(0, 1, 1), "$4800");
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_one_step_streams_large_reports_without_losing_preview_limits() {
    let mut w = Window::open();
    let source =
        "canvas.table('Revenue').cell('B2').value=7;print('é'.repeat(40000));print('Done');";
    let out = w
        .cli(&["run", "--one-step", "--eval", source], None)
        .unwrap();
    assert_eq!(out, format!("{}\nDone\n", "é".repeat(40000)));
    assert!(!w.rt.state.scripts.choice);
    w.script_menu("undo");
    assert_eq!(w.input(0, 1, 1), "$4800");
    let id = w.saved_script("print('x'.repeat(40000));");
    w.agent("run_script", json!({"script":id})).unwrap();
    w.finish_script();
    assert!(
        w.agent("read_script_output", json!({})).unwrap()["error"]["message"]
            .as_str()
            .unwrap()
            .contains("output is full")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_one_step_control_c_stops_the_matching_run_and_keeps_recovery() {
    const CHILD: &str = "TC_SCRIPT_INTERRUPT_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let marker =
            std::env::temp_dir().join(format!("script-interrupt-{}.txt", std::process::id()));
        let (mut pipe, writer) = std::io::pipe().unwrap();
        let mut blocked = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "canvas::tests::agent_tests::command_line_one_step_control_c_stops_the_matching_run_and_keeps_recovery", "--nocapture"])
            .env(CHILD, "blocked").env("TC_SCRIPT_INTERRUPT_MARKER", &marker)
            .stdout(writer.try_clone().unwrap()).stderr(writer)
            .spawn().unwrap();
        // Only a hang takes this long, also on a busy machine.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while !marker.exists() && std::time::Instant::now() < until {
            if blocked.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if !marker.exists() {
            let _ = blocked.kill();
            let _ = blocked.wait();
            panic!("Blocked combined Terminal output did not stop.");
        }
        let mut combined = Vec::new();
        std::io::Read::read_to_end(&mut pipe, &mut combined).unwrap();
        let result = blocked.wait().unwrap();
        std::fs::remove_file(marker).unwrap();
        assert!(result.success(), "{}", String::from_utf8_lossy(&combined));
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "canvas::tests::agent_tests::command_line_one_step_control_c_stops_the_matching_run_and_keeps_recovery", "--nocapture"])
            .env(CHILD, "1").output().unwrap();
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }
    let guard = cli::interrupt::Guard::new();
    let blocked = std::env::var(CHILD).unwrap() == "blocked";
    let mut w = Window::open();
    let args = [
        "run",
        "--one-step",
        "--eval",
        if blocked {
            "canvas.table('Revenue').cell('B2').value=7;print('x'.repeat(500000));while(true){}"
        } else {
            "canvas.table('Revenue').cell('B2').value=7;while(true){}"
        },
    ]
    .map(String::from)
    .to_vec();
    let mut sent = false;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut out: Box<dyn std::io::Write> = if blocked {
        Box::new(cli::interrupt::Output)
    } else {
        Box::new(Vec::<u8>::new())
    };
    let mut err: Box<dyn std::io::Write> = if blocked {
        Box::new(std::io::stderr().lock())
    } else {
        Box::new(Vec::<u8>::new())
    };
    let mut signal = None;
    let code = cli::execute_checked(
        &args,
        || Ok(None),
        |tool, args| {
            assert!(
                std::time::Instant::now() < until,
                "Terminal did not stop the script."
            );
            let result = w.caller(tool, args.clone(), "Command Line");
            if !sent && w.input(0, 1, 1) == "7" {
                sent = true;
                let pid = std::process::id().to_string();
                signal = Some(std::thread::spawn(move || {
                    if blocked {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                    assert!(
                        std::process::Command::new("/bin/kill")
                            .args(["-INT", &pid])
                            .status()
                            .unwrap()
                            .success()
                    );
                }));
            }
            result
        },
        &mut out,
        &mut err,
        || guard.interrupted(),
    );
    signal.unwrap().join().unwrap();
    w.finish_script();
    assert_eq!(code, 130);
    assert!(!w.rt.state.scripts.running() && w.rt.state.scripts.choice);
    assert_eq!(w.input(0, 1, 1), "7");
    w.agent("resolve_script", json!({"keep":false})).unwrap();
    assert_eq!(w.input(0, 1, 1), "$4800");
    if blocked {
        std::fs::write(
            std::env::var_os("TC_SCRIPT_INTERRUPT_MARKER").unwrap(),
            "Finished",
        )
        .unwrap();
    }
}

#[test]
fn command_line_commands_use_the_real_tools_and_one_undo_step() {
    let mut w = Window::open();
    let list = w.cli(&["list"], None).unwrap();
    let expected = "Sales overview (open)\n  Revenue  A1:D6\n  Summary  A1:D6\n";
    assert_eq!(list, expected);
    let raw = w.cli(&["list", "--json"], None).unwrap();
    let tools = w.cli(&["tools"], None).unwrap();
    for tool in (SERVICE.tools)() {
        let name = tool["name"].as_str().unwrap();
        assert!(tools.lines().any(|line| line.starts_with(name)));
    }

    for help in ["help", "--help"] {
        assert!(w.cli(&[help], None).unwrap().contains("write TABLE START"));
    }
    let call = w.cli(&["call", "list_canvases"], None).unwrap();
    assert_eq!(raw, call);
    let args = r#"{"function":"2x","x":[1,2]}"#;
    let call = w.cli(&["call", "evaluate_function", args], None).unwrap();
    let values: Json = serde_json::from_str(&call).unwrap();
    assert_eq!(values["values"], json!([[1, 2], [2, 4]]));
    let write = ["write", "Revenue", "B2", "=SUM(B3:B5)", "12", "yes"];
    let expected = "Revenue B2:D2\nB2  $7,200.00\n";
    assert_eq!(w.cli(&write, None).unwrap(), expected);
    for (col, input) in [(1, "=SUM(B3:B5)"), (2, "12"), (3, "yes")] {
        assert_eq!(w.input(0, col, 1), input);
    }
    assert_eq!(w.rt.state.project().results.display(0, B2), "$7,200.00");
    let said = &w.rt.state.said.as_ref().unwrap().message;
    assert_eq!(said, "Command Line wrote 3 cells in “Revenue”.");
    w.shortcut('z');
    assert_eq!(w.input(0, 1, 1), "$4800");

    let csv = "Item,Price\nTea,12\nTotal,=SUM(B2:B2)";
    let mut make = vec!["create", "Prices", "--canvas-name", "Sales overview"];
    make.extend(["--no-header", "--footer"]);
    assert_eq!(w.cli(&make, Some(csv)).unwrap(), "Prices A1:B3\nB3  12\n");
    assert!(!w.rt.state.project().tables[2].sheet.header && w.rt.state.project().tables[2].footer);
    let add = ["add", "Prices", "Coffee", "-4"];
    assert_eq!(w.cli(&add, None).unwrap(), "Prices A3:B3\n");
    assert_eq!(
        w.cli(&["read", "Prices", "--markdown"], None).unwrap(),
        "| Item | Price |\n| --- | --- |\n| Tea | 12 |\n| Coffee | -4 |\n| Total | 8 |\n"
    );
    let args = ["read", "Prices", "B4", "--markdown", "--formulas"];
    w.cli(&["write", "Prices", "B4", "=B2*B3*1"], None).unwrap();
    assert!(w.cli(&args, None).unwrap().starts_with("| =B2\\*B3\\*1 |"));
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[2].rows, 3);
    w.cli(&["add", "Prices"], Some("Coffee,-4\nMilk,3"))
        .unwrap();
    assert_eq!(w.rt.state.project().tables[2].rows, 5);
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables.len(), 2);
    w.cli(&["write", "Revenue", "B2", "--", "--json", "-label"], None)
        .unwrap();
    assert_eq!((w.input(0, 1, 1), w.input(0, 2, 1)), ("--json", "-label"));
    let chart = charts::Chart::new(0, Rect::cell(B2), [0.0; 2]);
    w.rt.state.project_mut().charts.push(chart);
    w.rt.state.project_mut().charts[0].title = Some("Margin".into());
    let mut reply = w.agent("list_canvases", json!({})).unwrap();
    reply["canvases"][0]["google"] = json!(true);
    reply["canvases"][0]["tables"][1]["name"] = json!("Q");
    reply["canvases"][0]["tables"][1]["pivot_of"] = json!("Revenue");
    let empty = json!({"name": "Empty", "tables": []});
    reply["canvases"].as_array_mut().unwrap().push(empty);
    let (mut out, mut err) = (vec![], vec![]);
    let call = |_: &str, _: &Json| Ok(reply.clone());
    let input = || panic!("Input was read.");
    let args = ["list".into()];
    let code = cli::execute(&args, input, call, &mut out, &mut err);
    assert_eq!(code, 0);
    assert!(err.is_empty());
    let expected = "Sales overview (open) (Google Sheets)\n  Revenue  A1:D6\n  Q        A1:D6 (pivot)\n  Chart: Margin\n\nEmpty\n";
    assert_eq!(String::from_utf8(out).unwrap(), expected);
}

#[test]
fn command_line_formats_round_trip_inputs_and_survive_reopening() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let rows = vec![
        vec!["Comma, and \"quotes\"", "Two\nlines", "=1+2", "-label"],
        vec!["2026-03-01", "-12", "'=literal", "a|b"],
    ];
    let input = json!(rows).to_string();
    w.cli(&["create", "Source", "--json"], Some(&input))
        .unwrap();
    w.cli(&["create", "Copy"], Some("")).unwrap();
    let check = ["read", "Copy", "A1:D2", "--formulas", "--json"];
    for flag in [None, Some("--tsv"), Some("--json")] {
        let mut read = vec!["read", "Source", "A1:D2", "--formulas"];
        let mut write = vec!["write", "Copy", "A1"];
        if let Some(flag) = flag {
            read.push(flag);
            write.push(flag);
        }
        let text = w.cli(&read, None).unwrap();
        w.cli(&write, Some(&text)).unwrap();
        let copied = w.cli(&check, None).unwrap();
        assert_eq!(serde_json::from_str::<Json>(&copied).unwrap(), json!(rows));
    }
    let shown = w.cli(&["read", "Copy", "C1:C2"], None).unwrap();
    assert_eq!(shown, "3\n=literal\n");
    w.cli(&["write", "Source", "A1"], Some("sep=;\na;b"))
        .unwrap();
    assert_eq!(
        w.cli(&["read", "Source", "A1:A2"], None).unwrap(),
        "sep=;\na;b\n"
    );
    w.cli(&["write", "Source", "A1", ""], None).unwrap();
    let blank = w.cli(&["read", "Source", "A1"], None).unwrap();
    assert_eq!(blank, "\n");
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    let saved = w.cli(&check, None).unwrap();
    assert_eq!(serde_json::from_str::<Json>(&saved).unwrap(), json!(rows));
}

#[test]
fn command_line_reads_large_tables_and_json_numbers_are_exact() {
    use crate::engine::Value;
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.rows = 1251;
        t.sheet.enter(Pos::new(3, 1250), "=1+2");
        t.sheet
            .restyle(Rect::cell(B2), |style| style.format = Format::Percent);
        p.recalculate();
    });
    w.cli(&["write", "Revenue", "B2", "-12"], None).unwrap();
    assert_eq!(w.rt.state.project().results.value(0, B2), Value::Num(-0.12));
    let args = ["write", "Revenue", "B2", "--json"];
    let wrote = w.cli(&args, Some("[[-0.25]]")).unwrap();
    assert_eq!(serde_json::from_str::<Json>(&wrote).unwrap()["range"], "B2");
    assert_eq!(w.rt.state.project().results.value(0, B2), Value::Num(-0.25));
    // As in the formula bar, so that writing it back means the same.
    let share = w
        .cli(&["read", "Revenue", "B2", "--formulas"], None)
        .unwrap();
    assert_eq!(share, "-25%\n");
    w.cli(&["write", "Revenue", "B2"], Some(&share)).unwrap();
    assert_eq!(w.rt.state.project().results.value(0, B2), Value::Num(-0.25));
    // Not even a split second gets lost.
    w.cli(&["write", "Revenue", "C2"], Some("2026-01-05"))
        .unwrap();
    w.cli(
        &["write", "Revenue", "C2", "--json"],
        Some("[[46027.000001]]"),
    )
    .unwrap();
    let args = ["read", "Revenue", "C2", "--formulas"];
    assert_eq!(w.cli(&args, None).unwrap(), "46027.000001\n");
    // In one go, since anyone could sort the table between two parts of it.
    let args = ["read", "Revenue", "--json", "--formulas"].map(str::to_owned);
    let (mut out, mut asked) = (vec![], vec![]);
    let call = |tool: &str, args: &Json| {
        asked.push(args.clone());
        w.caller(tool, args.clone(), "Command Line")
    };
    let input = || panic!("Input was read.");
    assert_eq!(cli::execute(&args, input, call, &mut out, &mut vec![]), 0);
    assert_eq!(asked, [json!({"table": "Revenue", "all": true})]);
    let rows: Json = serde_json::from_slice(&out).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1251);
    assert_eq!(rows[1250][3], "=1+2");
}

#[test]
fn command_line_mistakes_have_exit_two_and_tool_errors_keep_the_message() {
    let mut w = Window::open();
    let mut args = vec!["write", "Revenue", "B2", "=1/0"];
    for json in [false, true] {
        args.extend(json.then_some("--json"));
        let (code, out, err) = w.cli_output(&args, None);
        assert_eq!(code, 0);
        assert!(err.contains("B2  #DIV/0!") && err.contains("Summary::B2"));
        assert!(err.lines().all(|line| line.contains("#DIV/0!")));
        if json {
            let result: Json = serde_json::from_str(&out).unwrap();
            assert_eq!(result["results"]["B2"], "#DIV/0!");
        } else {
            assert_eq!(out, "Revenue B2\nB2  #DIV/0!\n");
        }
    }
    let long = "1\n".repeat(2001);
    let wrong: &[(&[&str], Option<&str>)] = &[
        (&["unknown"], None),
        (&["list", "extra"], None),
        (&["read"], None),
        (&["read", "Revenue", "bad"], None),
        (&["read", "Revenue", "--tsv", "--json"], None),
        (&["read", "Revenue", "--unknown"], None),
        (&["write", "Revenue", "A1:B2", "1"], None),
        (&["write", "Revenue", "B2", "--tsv", "1"], None),
        (&["write", "Revenue", "B2"], None),
        (&["write", "Revenue", "B2"], Some("")),
        (&["add", "Revenue", "--json"], Some("[]")),
        (&["add", "Revenue", "--json"], Some("[[{}]]")),
        (&["add", "Revenue"], Some("\"unfinished")),
        (&["add", "Revenue"], Some(&long)),
        (&["create", "Extra", "value"], Some("")),
        (&["create", "Extra", "--canvas-name"], Some("")),
        (&["call", "unknown"], None),
        (&["call", "read_table", "bad"], None),
        (&["call", "read_table", "[]"], None),
    ];
    for &(args, input) in wrong {
        let (code, message) = w.cli(args, input).unwrap_err();
        assert_eq!(code, 2, "{args:?}: {message}");
        let hint = "tables --canvas help";
        assert!(message.contains(hint), "{args:?}: {message}");
    }
    let args = json!({"table": "Missing"});
    let message = w.agent("read_table", args).unwrap_err();
    let error = w.cli(&["read", "Missing"], None).unwrap_err();
    assert_eq!(error, (1, message + "\n"));
    w.rt.click("table-0-B2");
    w.keys("19");
    for (args, input) in [
        (vec!["write", "Revenue", "C2", "20"], None),
        (vec!["add", "Revenue", "20"], None),
        (vec!["create", "Busy"], Some("")),
    ] {
        let (code, message) = w.cli(&args, input).unwrap_err();
        assert_eq!(code, 1);
        assert!(message.contains("typing in B2"), "{message}");
    }
    assert_eq!(w.input(0, 2, 1), "$1900");
}

#[test]
fn command_line_closed_pipes_do_not_panic_or_read_standard_input() {
    use std::io::{self, Write};
    struct Pipe(bool);
    impl Write for Pipe {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0
                .then_some(bytes.len())
                .ok_or(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }
    for writes in [false, true] {
        let commands = [
            vec!["help".into()],
            #[cfg(target_os = "macos")]
            vec![
                "run".into(),
                "--eval".into(),
                "print('Hi'); tool('list_canvases');".into(),
            ],
        ];
        for args in commands {
            let mut err = vec![];
            let input = || panic!("Input was read.");
            let call = |_: &str, _: &Json| panic!("A tool was called.");
            let code = cli::execute(&args, input, call, &mut Pipe(writes), &mut err);
            assert_eq!((code, err), (0, vec![]));
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_read_edit_undo_and_reopen() {
    let file = super::persistence_tests::Workspace::new();
    let path = file.path().with_file_name("report.js");
    let source = "const sales = canvas.table('Revenue');\nconst rows = sales.rows;\nsales.add({Channel: args[0], Sales: rows[0].Sales + rows[1].Sales});\nprint(args, sales.cell('B7').value, sales.cell('B2').text, sales.cell('B7').input);";
    std::fs::write(&path, source).unwrap();
    let mut w = file.open();
    let run = ["run", path.to_str().unwrap(), "March", "2026"];
    assert_eq!(
        w.cli(&run, None).unwrap(),
        "[\"March\",\"2026\"] 8000 $4,800.00 8000\n"
    );
    assert_eq!(w.input(0, 0, 6), "March");
    assert_eq!((w.input(0, 2, 6), w.input(0, 3, 6)), ("", "=B7-C7"));
    let edit = "const s = canvas.table('Revenue'); s.cell('B2').value = 5000; s.range('A3:B4').values = [['Tea',4],['Milk',2]]; print(s.cell('D2').input, s.range('A3:B4').values);";
    assert_eq!(
        w.cli(&["run", "--eval", edit], None).unwrap(),
        "=B2-C2 [[\"Tea\",4],[\"Milk\",2]]\n"
    );
    assert_eq!((w.input(0, 1, 1), w.input(0, 0, 2)), ("5000", "Tea"));
    w.shortcut('z');
    assert_eq!((w.input(0, 1, 1), w.input(0, 0, 2)), ("5000", "Retail"));
    w.shortcut('z');
    assert_eq!(w.input(0, 1, 1), "$4800");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].rows, 6);
    w.cli(&run, None).unwrap();
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.input(0, 0, 6), "March");
    assert_eq!(
        w.cli(
            &[
                "run",
                "--eval",
                "print(canvas.table('Revenue').rows.length)"
            ],
            None
        )
        .unwrap(),
        "6\n"
    );
    std::fs::write(&path, "\n\ncanvas.table('Revenu')").unwrap();
    let (code, message) = w.cli(&run, None).unwrap_err();
    assert_eq!(code, 1);
    assert!(
        message.starts_with(&format!("{}:3: ", path.display())),
        "{message}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_locate_errors_and_allow_catching_tool_failures() {
    let mut w = Window::open();
    for (source, expected) in [
        (
            "\n\ncanvas.table('Revenu');",
            "There is no table named “Revenu”.",
        ),
        ("\n\nconst = ;", "SyntaxError"),
        ("\n\nthrow new Error('First\\nSecond');", "First Second"),
    ] {
        let (code, out, err) = w.cli_output(&["run", "-"], Some(source));
        assert_eq!((code, out.as_str()), (1, ""));
        assert!(err.starts_with("<stdin>:3: "), "{err}");
        assert_eq!(err.lines().count(), 1);
        if expected != "SyntaxError" {
            assert!(err.contains(expected), "{err}");
        }
    }
    let source = "\n\ncanvas.table('Revenue').add({Missing: 3});";
    let (code, message) = w.cli(&["run", "--eval", source], None).unwrap_err();
    assert_eq!(code, 1);
    assert!(
        message.starts_with("<eval>:3: ") && message.contains("no heading named “Missing”"),
        "{message}"
    );
    let source = "try { tool('read_table', {table:'Missing'}); } catch (e) { print('Caught', e.message.includes('Missing')); } print(tool('evaluate_function', {function:'2x', x:[1,2]}).values);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "Caught true\n[[1,2],[2,4]]\n"
    );
    let (code, out, err) = w.cli_output(
        &["run", "--eval", "print('Before');\ncanvas.table('Missing')"],
        None,
    );
    assert_eq!((code, out.as_str()), (1, "Before\n"));
    assert!(err.starts_with("<eval>:2: "), "{err}");
    w.rt.click("table-0-B2");
    w.keys("19");
    let source =
        "try { canvas.table('Revenue').cell('C2').value = 20; } catch (e) { print(e.message); }";
    assert!(
        w.cli(&["run", "--eval", source], None)
            .unwrap()
            .contains("typing in B2")
    );
    assert_eq!(w.input(0, 2, 1), "$1900");
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_create_and_read_a_whole_table_in_one_call() {
    let mut w = Window::open();
    let source = "const t = canvas.addTable('Fifty', Array.from({length:50}, (_,i) => [i, i+1]), {header:false}); print(t.size, t.rows.length);";
    let args = ["run".into(), "--eval".into(), source.into()];
    let (mut made, mut reads, mut out, mut err) = (0, 0, vec![], vec![]);
    let code = cli::execute(
        &args,
        || panic!("Input was read."),
        |tool, args| {
            made += usize::from(tool == "create_table");
            w.caller(tool, args.clone(), "Command Line")
        },
        &mut out,
        &mut err,
    );
    assert_eq!((code, made, err), (0, 1, vec![]));
    assert_eq!(String::from_utf8(out).unwrap(), "A1:B50 50\n");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables.len(), 2);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].rows = 1251;
        p.tables[0].footer = false;
        p.tables[0].sheet.enter(Pos::new(3, 1250), "End");
        p.recalculate();
    });
    let source = "const s = canvas.table('Revenue'); const rows = s.rows; print(rows.length, rows[1249].Profit);";
    let args = ["run".into(), "--eval".into(), source.into()];
    let (mut out, mut err) = (vec![], vec![]);
    let code = cli::execute(
        &args,
        || panic!("Input was read."),
        |tool, args| {
            reads += usize::from(tool == "read_table");
            w.caller(tool, args.clone(), "Command Line")
        },
        &mut out,
        &mut err,
    );
    assert_eq!((code, reads, err), (0, 1, vec![]));
    assert_eq!(String::from_utf8(out).unwrap(), "1250 End\n");
    let source = "print(canvas.table('Revenue').range('A1:D1251').values.length)";
    assert_eq!(w.cli(&["run", "--eval", source], None).unwrap(), "1251\n");
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_use_shown_headings_plain_values_and_exact_canvases() {
    let mut w = Window::open();
    w.menu("project-0", "duplicate");
    let source = "const c = canvases.find(c => !c.open); const s = c.table('Revenue'); s.cell('B2').value = 12; print(canvasNamed(c.name).table('Revenue').cell('B2').value, canvas.table('Revenue').cell('B2').value);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "12 4800\n"
    );
    let source = "const c = canvas; const before = canvases.find(x => x.id === c.id).tables.length; c.addTable('Names', [['Same','Same','','$3'],[1,true,'2026-03-01','x'],['Total',2,3,4]], {footer:true}); print(canvases.find(x => x.id === c.id).tables.length - before); const t = c.table('Names'); print(t.rows); t.add({B: false}); t.cell('D2').value = null; print(t.cell('D2').value, t.cell('C2').value);";
    let out = w.cli(&["run", "--eval", source], None).unwrap();
    assert_eq!(
        out,
        "1\n[{\"A\":1,\"B\":true,\"C\":\"2026-03-01\",\"$3.00\":\"x\"}]\nnull 2026-03-01\n"
    );
    assert_eq!((w.input(2, 0, 2), w.input(2, 1, 2)), ("", "FALSE"));
    let source = "print(typeof require, typeof fetch, typeof XMLHttpRequest, typeof process, typeof ObjC, typeof __tablesCall);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "undefined undefined undefined undefined undefined undefined\n"
    );
    for source in [
        "canvas.table('Names').cell('A1:B2')",
        "canvas.table('Names').range('A1').values = [[1,2]]",
        "tool('list_canvases', {toJSON(){}})",
    ] {
        assert_eq!(w.cli(&["run", "--eval", source], None).unwrap_err().0, 1);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_values_leave_matching_cells_alone() {
    let mut w = Window::open();
    let source = "const t = canvas.addTable('Types', [[\"'007\",'14:05','=1/0']], {header:false}); const r = t.range('A1:C1'); r.values = r.values; r.values = [['007','15:05:00','#DIV/0!']]; t.cell('A1').value = t.cell('A1').value;";
    w.cli(&["run", "--eval", source], None).unwrap();
    assert_eq!(
        [w.input(2, 0, 0), w.input(2, 1, 0), w.input(2, 2, 0)],
        ["'007", "15:05:00", "=1/0"]
    );
    w.shortcut('z');
    assert_eq!(w.input(2, 1, 0), "14:05");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables.len(), 2);
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_blanks_stay_and_formulas_that_show_nothing_too() {
    let mut w = Window::open();
    let source = "const q = canvas.addTable('Qty', [['Qty','Double'],[1,'=A2*2'],[2,'=A3*2'],[]]); q.range('A4:B4').values = [[3, null]]; q.add([[4, null]]); print(q.cell('B4').value, q.cell('B5').value, q.cell('A5').value, q.range('A2:B3').inputs);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "null null 4 [[\"1\",\"=A2*2\"],[\"2\",\"=A3*2\"]]\n"
    );
    let source = "const t = canvas.addTable('Blank', [[0, '=IF(A1=0,\"\",A1*2)']], {header:false}); const r = t.range('A1:B1'); r.values = r.values; r.values = [[1, '']]; t.cell('A1').value = 3; print(t.cell('B1').value); r.values = [[3, null]]; print(t.cell('B1').value); t.cell('B1').text = '4';";
    let (code, out, err) = w.cli_output(&["run", "--eval", source], None);
    assert_eq!((code, out.as_str()), (1, "6\nnull\n"));
    assert!(err.contains("Set value or input."));
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_inputs_copy_exactly_without_shifting() {
    let mut w = Window::open();
    let source = "const a = canvas.addTable('Source', [[\"'007\",'=1+2'],[\"'TRUE\",'=B1+1']], {header:false}).range('A1:B2'); const b = canvas.addTable('Copy', [], {header:false}).range('C3:D4'); b.inputs = a.inputs; print(b.inputs);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "[[\"'007\",\"=1+2\"],[\"'TRUE\",\"=B1+1\"]]\n"
    );
    assert_eq!(w.input(3, 3, 3), "=B1+1");
    w.shortcut('z');
    assert_eq!(w.input(3, 2, 2), "");
    // 7 stays 7 where percentages show, and an explicit blank isn't filled with a formula.
    let source = "const t = canvas.addTable('Rates', [[7, '10%']], {header:false}); t.range('B1').inputs = t.range('A1').inputs; const q = canvas.addTable('Qty', [['Qty','Double'],[1,'=A2*2'],[2,'=A3*2'],[]]); q.range('A4:B4').values = [[3, null]]; q.add([[4, null]]); print(t.cell('B1').value, q.cell('B4').value, q.cell('B5').value, q.cell('A5').value);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "7 null null 4\n"
    );
    let source = "const a = canvas.addTable('From', [['7.50', null, 'x']], {header:false}); a.cell('C1').value = 'y'; const t = canvas.addTable('To', [['10%','=A1*2','x'],['20%','=A2*2','y'],[]]); t.range('A3:C3').inputs = a.range('A1:C1').inputs; print(t.range('A3:C3').values);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "[[7.5,null,\"y\"]]\n"
    );
    let args = json!({"table": "To", "start": "C3", "rows": [["2026-03-01T14:05"]], "exact": true});
    w.agent("write_cells", args).unwrap();
    let p = w.rt.state.project();
    let text = p.results.value(p.tables.len() - 1, Pos::new(2, 2));
    assert_eq!(text, crate::engine::Value::text("2026-03-01T14:05"));
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_inputs_keep_text_text_and_formulas_formulas() {
    let mut w = Window::open();
    let texts = ["00501", "501", "=1+1", "2026-03-01T14:05", "'x"];
    let source = "canvas.addTable('Codes', Array(5).fill(['', '', '']), {header:false});";
    w.cli(&["run", "--eval", source], None).unwrap();
    w.rt.update(|s, _| {
        let sheet = &mut s.project_mut().tables[2].sheet;
        let area = Rect::new(Pos::new(0, 0), Pos::new(1, 4));
        sheet.restyle(area, |s| s.format = Format::Text);
        for (row, text) in texts.iter().enumerate() {
            sheet.enter(Pos::new(0, row as u32), text);
        }
        s.project_mut().recalculate();
    });
    // Into cells for text as it is, and into others so that it stays text, also on the way back.
    let source = "const t = canvas.table('Codes'), a = t.range('A1:A5'), b = t.range('B1:B5'), c = t.range('C1:C5'); b.inputs = a.inputs; c.inputs = b.inputs; b.inputs = c.inputs; print(t.range('A1:C5').values);";
    let row = |text| format!("[\"{text}\",\"{text}\",\"{text}\"]");
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        format!("[{}]\n", texts.map(row).join(","))
    );
    assert_eq!([w.input(2, 1, 0), w.input(2, 2, 0)], ["00501", "'00501"]);
    // What the command line reads and writes is what someone sees and types.
    let read = ["read", "Codes", "A1:A5", "--formulas", "--json"];
    let typed = w.cli(&read, None).unwrap();
    w.cli(&["write", "Codes", "A1", "--json"], Some(&typed))
        .unwrap();
    assert_eq!(w.cli(&read, None).unwrap(), typed);
    assert_eq!(w.input(2, 0, 0), "00501");
    // Numbers, dates and formulas are themselves again after a cell for text, a percentage or a time,
    // to the last digit, and nothing of a pop-up menu gets in the way.
    let inputs = [
        "7",
        "0.1234567890123456",
        "0.5000000000000004",
        "0.0000000001",
        "Jan 5, 2026 7:08 PM",
        "$5",
        "12%",
        "TRUE",
        "'",
        "=1+1",
    ];
    for format in [
        Format::Text,
        Format::Percent,
        Format::Custom(Pattern::new("h:mm")),
        Format::Menu(Pattern::new("=1+1\n7\n$5")),
    ] {
        w.rt.update(|s, _| {
            let sheet = &mut s.project_mut().tables[2].sheet;
            let area = Rect::new(Pos::new(0, 0), Pos::new(1, 9));
            sheet.clear(area);
            sheet.restyle(area, |s| *s = Style::default());
            sheet.restyle(Rect::new(Pos::new(1, 0), area.max), |s| s.format = format);
        });
        let values = |w: &Window, col| {
            let p = w.rt.state.project();
            (0..10)
                .map(|row| p.results.value(2, Pos::new(col, row)))
                .collect::<Vec<_>>()
        };
        let run = |w: &mut Window, source: &str| {
            let source = format!(
                "const t = canvas.table('Codes'), a = t.range('A1:A10'), b = t.range('B1:B10'); {source}"
            );
            w.cli(&["run", "--eval", &source], None).unwrap();
        };
        let typed = json!(inputs.map(|input| [input]));
        run(&mut w, &format!("a.inputs = {typed};"));
        let was = values(&w, 0);
        run(
            &mut w,
            "b.inputs = a.inputs; a.values = Array(10).fill([null]); a.inputs = b.inputs;",
        );
        assert_eq!(values(&w, 1), was, "{format:?}");
        assert_eq!(values(&w, 0), was, "{format:?}");
        assert_eq!(was[8], crate::engine::Value::text(""));
    }
    w.rt.update(|s, _| {
        let area = Rect::new(Pos::new(0, 0), Pos::new(1, 0));
        let sheet = &mut s.project_mut().tables[2].sheet;
        sheet.restyle(area, |s| s.format = Format::Text);
    });
    let source =
        "const r = canvas.table('Codes').range('A1:B1'); r.inputs = [[7, true]]; print(r.values);";
    let out = w.cli(&["run", "--eval", source], None).unwrap();
    assert_eq!(out, "[[7,true]]\n");
    let args = json!({"table": "Codes", "plain": true, "exact": true});
    assert!(
        w.agent("read_table", args)
            .unwrap_err()
            .contains("not both")
    );
    // A formula stays one in a cell for text, and an unfinished one stays unfinished.
    let source = "const t = canvas.table('Codes'); t.cell('C1').input = '=1+1'; t.cell('B1').input = t.cell('C1').input; t.cell('C2').input = t.cell('B1').input; t.cell('C3').input = '=SUM(1'; print(t.cell('B1').value, t.cell('C2').value, t.cell('C3').input);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "2 2 =SUM(1\n"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_dates_accept_iso_times_and_growing_writes() {
    let mut w = Window::open();
    let source = "const t = canvas.addTable('Times', [['']], {header:false}); t.range('A1:B1').values = [['2026-03-01T14:05','2026-03-01T14:05:30']]; t.cell('C3').value = 42; print(t.range('A1:B1').values, t.cell('C3').value);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "[[\"2026-03-01T14:05:00\",\"2026-03-01T14:05:30\"]] 42\n"
    );
    for col in 0..2 {
        assert!(matches!(
            w.rt.state.project().results.value(2, Pos::new(col, 0)),
            crate::engine::Value::Num(_)
        ));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_fa1_omitted_values_keep_formulas_and_footer() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let source = concat!(
        "const t = canvas.addTable('Orders', ",
        "[['Client','Qty','Unit price','Total'],",
        "['Tea',1,'$190','=B2*C2'],['Coffee',2,'$190','=B3*C3'],",
        "['Total','','','=SUM(D2:D3)']], {footer:true}); ",
        "t.add({Client:'Ali', Qty:2, 'Unit price':190}); ",
        "print(t.cell('D4').value, t.cell('D5').value, t.cell('D4').text);",
    );
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "380 950 $380.00\n"
    );
    assert_eq!(w.input(2, 3, 3), "=B4*C4");
    assert_eq!(w.input(2, 3, 4), "=SUM(D2:D4)");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[2].rows, 4);
    assert_eq!(w.input(2, 3, 3), "=SUM(D2:D3)");
    w.run("redo");
    assert_eq!(w.input(2, 3, 3), "=B4*C4");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.results.value(2, Pos::new(3, 3)), Value::Num(380.0));
    assert_eq!(p.results.value(2, Pos::new(3, 4)), Value::Num(950.0));
    assert_eq!(w.input(2, 3, 4), "=SUM(D2:D4)");
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_fa1_middle_omissions_differ_from_explicit_blanks() {
    for (total, expected) in [
        (", Total:null", "null"),
        (", Total:''", "null"),
        ("", "380"),
    ] {
        let mut w = Window::open();
        let source = format!(
            "const t = canvas.addTable('Orders', \
             [['Client','Total','Qty','Unit price'],\
             ['Tea','=C2*D2',1,190],['Coffee','=C3*D3',2,190]]); \
             t.add({{Client:'Ali', Qty:2, 'Unit price':190{total}}}); \
             t.add({{}}); \
             print(t.cell('B4').value, t.cell('C4').value, t.cell('D4').value, \
             t.cell('B5').value, t.size);"
        );
        assert_eq!(
            w.cli(&["run", "--eval", &source], None).unwrap(),
            format!("{expected} 2 190 null A1:D5\n"),
            "{total}"
        );
        assert_eq!(
            w.input(2, 1, 3),
            if total.is_empty() { "=C4*D4" } else { "" }
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_fa1_reply_covers_omitted_columns() {
    let mut w = Window::open();
    let i = w.with_table(
        "Orders",
        &[
            ["Client", "Qty", "Unit price", "Total"],
            ["Tea", "1", "190", "=B2*C2"],
            ["Coffee", "2", "190", "=B3*C3"],
        ],
    );
    w.rt.update(|s, _| {
        s.project_mut().tables[i].hidden_cols.insert(3);
    });
    let source = concat!(
        "const t = canvas.table('Orders'); ",
        "const added = t.add({Client:'Ali', Qty:2, 'Unit price':190}); ",
        "print(added.range, added.hidden_columns, ",
        "t.range(added.range).values, added.results); ",
        "print(t.add([['Bob',2,190]]).range);",
    );
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "A4:D4 [\"D\"] [[\"Ali\",2,190,380]] {\"D4\":\"380\"}\nA5:C5\n"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_fa1_heading_getters_are_read_once() {
    let mut w = Window::open();
    let source = concat!(
        "const t = canvas.addTable('Orders', ",
        "[['Client','Qty','Unit price','Total'],",
        "['Tea',1,190,'=B2*C2'],['Coffee',2,190,'=B3*C3']]); ",
        "const quantities = [2,3]; ",
        "t.add({Client:'Ali', get Qty() {return quantities.shift();}, 'Unit price':190}); ",
        "print(t.cell('B4').value, t.cell('D4').value, quantities);",
    );
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "2 380 [3]\n"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_add_null_leaves_a_formula_column_empty() {
    let mut w = Window::open();
    let source = "const t = canvas.addTable('Qty', [['Qty','Double'],[1,'=A2*2'],[2,'=A3*2']]); t.add({Qty:3, Double:null}); print(t.cell('B4').value);";
    assert_eq!(w.cli(&["run", "--eval", source], None).unwrap(), "null\n");
    assert_eq!(w.input(2, 1, 3), "");
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_rows_include_empty_body_rows() {
    let mut w = Window::open();
    let source = "const a = canvas.addTable('Tail', [['Qty'],[1],[],[],[]], {footer:true}); const b = canvas.addTable('Empty', [[''],[''],['']], {header:false}); print(a.rows, b.rows);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "[{\"Qty\":1},{\"Qty\":null},{\"Qty\":null}] [{\"A\":null},{\"A\":null},{\"A\":null}]\n"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_rejects_null_tool_names() {
    let mut w = Window::open();
    let (code, out, err) = w.cli_output(
        &["run", "--eval", "tool('print\\0hidden', {text:'Oops'})"],
        None,
    );
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("null character"), "{err}");
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_checks_addresses_before_removing_dollars() {
    let mut w = Window::open();
    let source = "canvas.table('Revenue').cell('A1$0').value = 99";
    assert_eq!(w.cli(&["run", "--eval", source], None).unwrap_err().0, 1);
    let source = "canvas.table('Revenue').cell('$B$2').value = 5; print(canvas.table('Revenue').cell('$B$2').value)";
    assert_eq!(w.cli(&["run", "--eval", source], None).unwrap(), "5\n");
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_ids_win_before_names_are_read() {
    let mut w = Window::open();
    w.menu("project-0", "duplicate");
    w.rt.update(|s, _| {
        s.projects[0].name = s.projects[1].id.to_string();
        let p = s.project_mut();
        p.tables[0].name = p.tables[1].id.to_string();
    });
    let source = "const c = canvas; const ids = [c.id, c.tables[1].id]; const string = String; globalThis.String = v => {if (ids.includes(v)) throw new Error('An id was treated as a name.'); return string(v)}; print(c.table(ids[1]).id === ids[1], canvasNamed(ids[0]).id === ids[0]);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "true true\n"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_thrown_text_has_no_invented_line() {
    let mut w = Window::open();
    let (code, out, err) = w.cli_output(&["run", "--eval", "\n\nthrow 'Stopped.'"], None);
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (1, "", "<eval>: Stopped.\n")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_model_finds_columns_and_reads_live_lists() {
    let mut w = Window::open();
    let source = r#"
const c = canvas, t = c.getTable("Revenue");
print(t.header, t.columns.map(c => c.name));
print(t.find("sales").getValue(), t.find("B").getDisplayValue());
const before = c.getTables().length;
c.addTable("Archive", [["Name"], ["Tea"]]);
print(c.tables.length - before, c.tables.at(-1).getCell("A2").getValue());
print(c.charts);
"#;
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "[\"Channel\",\"Sales\",\"Costs\",\"Profit\"] [\"Channel\",\"Sales\",\"Costs\",\"Profit\"]\nSales Sales\n1 Tea\n[]\n"
    );
    w.rt.click("table-0-B2");
    w.tool("add-chart");
    assert_eq!(
        w.cli(&["run", "--eval", "print(canvas.charts)"], None)
            .unwrap(),
        "[\"Revenue\"]\n"
    );
    let source = r#"
const t = canvas.addTable("Names", [["Same","Same","", "$3"],[1,2,3,4]]);
print(t.header, t.columns.map(c => c.name), t.find("B").getValues());
const plain = canvas.addTable("Plain", [[1,2]], {header:false});
print(plain.header, plain.find("A").getValues());
const empty = canvas.addTable("Empty", [], {header:false});
print(empty.columns.length, empty.find("D").values.length);
"#;
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "[\"Same\",\"Same\",\"\",\"$3.00\"] [\"A\",\"B\",\"C\",\"$3.00\"] [[\"Same\"],[2]]\n[] [[1]]\n4 6\n"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_model_clear_preserves_style_notes_and_one_undo() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, _| {
        s.project_mut().tables[0]
            .sheet
            .set_note(B2, Some("Keep this note."));
    });
    w.rt.frame(FRAME);
    let source = r#"
const t = canvas.getTable("Revenue"), r = t.getRange("B2:D3");
r.clear().clearContent();
print(r.getValues(), t.getRange("A2").getDisplayValues());
"#;
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "[[null,null,null],[null,null,null]] [[\"Online\"]]\n"
    );
    let t = &w.rt.state.project().tables[0];
    assert_eq!(t.sheet.style(B2).format, Format::Currency);
    assert_eq!(t.sheet.note(B2), Some("Keep this note."));
    w.shortcut('z');
    assert_eq!(w.input(0, 1, 1), "$4800");
    let source = r#"
const t = canvas.getTable("Revenue");
t.getCell("B2").setValue(8);
t.getRange("C2:D2").setInputs([["'007", "=B2*2"]]);
print(t.getRange("B2:D2").getValues(), t.getRange("C2:D2").getInputs());
t.getRange("B3:C3").setValues([[2,3]]);
"#;
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "[[8,\"007\",16]] [[\"'007\",\"=B2*2\"]]\n"
    );
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(
        w.cli(
            &[
                "run",
                "--eval",
                "print(canvas.table('Revenue').cell('D2').value)"
            ],
            None
        )
        .unwrap(),
        "16\n"
    );
    let source = "canvas.table('Revenue').addRows({Channel:'Phone', Sales:9})";
    w.cli(&["run", "--eval", source], None).unwrap();
    assert_eq!(w.input(0, 0, 6), "Phone");
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_model_mistakes_say_what_to_choose() {
    let mut w = Window::open();
    for (source, message) in [
        ("canvas.table('Missing')", "Choose “Revenue”, “Summary”"),
        ("canvasNamed('Missing')", "Choose “Sales overview”"),
        (
            "canvas.table('Revenue').find('Missing')",
            "Choose “Channel”, “Sales”",
        ),
        (
            "canvas.table('Revenue').add({Missing:3})",
            "Choose “Channel”, “Sales”",
        ),
        (
            "canvas.addTable('Invalid', [], {headers:true})",
            "Table options are header and footer",
        ),
        (
            "canvas.addTable('Invalid', [], {footer:1})",
            "Set each to true or false",
        ),
    ] {
        let (code, error) = w.cli(&["run", "--eval", source], None).unwrap_err();
        assert_eq!(code, 1);
        assert!(error.contains(message), "{error}");
        assert_eq!(w.rt.state.project().tables.len(), 2);
    }
    let source = "const t = canvas.addTable('Case', [['Name', 'name']]); t.find('name')";
    assert!(
        w.cli(&["run", "--eval", source], None)
            .unwrap_err()
            .1
            .contains("Use a column letter")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_model_find_uses_shown_headings_before_letters() {
    let mut w = Window::open();
    let source = r#"
const t = canvas.addTable("Letters", [["","A","B"],["Sam",10,20]]);
t.find(t.header[1]).clear();
print(t.range("A2:C2").values);
const s = canvas.addTable("Spaces", [["'Sales ","Sales"],[10,20]]);
try { s.find(s.header[0]).clear(); } catch(e) { print(e.message.includes("Several")); }
print(s.range("A2:B2").values);
const u = canvas.addTable("Unique", [["'Sales "],[30]]);
print(u.find(u.header[0]).values);
"#;
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "[[\"Sam\",null,20]]\ntrue\n[[10,20]]\n[[\"Sales \"],[30]]\n"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_model_lists_keep_metadata_and_json() {
    let mut w = Window::open();
    let source = "print(canvas.tables.filter(t => t.used).map(t => [t.name,t.size,t.pivot_of])); print(canvases);";
    let out = w.cli(&["run", "--eval", source], None).unwrap();
    let mut lines = out.lines();
    assert_eq!(
        lines.next().unwrap(),
        "[[\"Revenue\",\"A1:D6\",null],[\"Summary\",\"A1:D6\",null]]"
    );
    let all: Json = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(all[0]["tables"][0]["size"], "A1:D6");
    assert_eq!(all[0]["tables"][0]["used"], "A1:D6");
    assert_eq!(all[0]["charts"], json!([]));
    let out = w
        .cli(&["run", "--eval", "print(canvas.tables[0])"], None)
        .unwrap();
    let table: Json = serde_json::from_str(&out).unwrap();
    assert_eq!(table["used"], "A1:D6");
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_model_clear_never_formats_empty_rows() {
    let mut w = Window::open();
    let source = "canvas.addTable('Styles', [['Price','Rate'],['$10','10%'],[]]); canvas.table('Styles').range('A2:A3').clear();";
    w.cli(&["run", "--eval", source], None).unwrap();
    let t = &w.rt.state.project().tables[2];
    assert_eq!(t.sheet.style(Pos::new(0, 2)), Style::default());
    assert_eq!(t.sheet.style(Pos::new(1, 2)), Style::default());
    assert_eq!(t.sheet.style(Pos::new(1, 1)).format, Format::Percent);
    w.shortcut('z');
    assert_eq!(w.input(2, 0, 1), "$10");
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_model_listing_reports_keep_added_fields() {
    let mut w = Window::open();
    let source = r#"
const report = canvases.flatMap(c => c.tables.map(t => ({...t, canvas:c.name})));
print(report.filter(t => t.used).length);
const t = canvas.tables[0]; t.owner = "Sam"; print(t);
const c = canvas; c.period = "March"; print(c);
"#;
    let out = w.cli(&["run", "--eval", source], None).unwrap();
    let mut lines = out.lines();
    assert_eq!(lines.next().unwrap(), "2");
    let table: Json = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(table["owner"], "Sam");
    assert_eq!(table["size"], "A1:D6");
    let canvas: Json = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(canvas["period"], "March");
    assert_eq!(canvas["tables"][0]["used"], "A1:D6");
    assert_eq!(canvas["charts"], json!([]));
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_model_listed_tables_follow_growth() {
    let mut w = Window::open();
    let source = r#"
const t = canvas.getTables().find(t => t.name === "Summary");
print(t.addRows([["Tax",90]]).size, t.size, t.used);
print(t.getRange(t.size).getValues().at(-1));
t.getCell("E8").setValue(1); print(t.size, t.used);
t.getRange("F9").setValues([[2]]); print(t.size, t.used);
"#;
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "A1:D7 A1:D7 A1:D7\n[\"Tax\",90,null,90]\nA1:E8 A1:E8\nA1:F9 A1:F9\n"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn script_editor_edits_finds_copies_undoes_and_reopens() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let active = w.rt.state.project().active;
    w.script_menu("script-new");
    w.shortcut('a');
    w.keys("print('Tea');");
    assert_eq!(w.rt.state.scripts.saved[0].source, "print('Tea');");
    let id = w.rt.state.scripts.saved[0].id;
    w.rt.click(&format!("script-edit-{id}"));
    w.shortcut('z');
    assert_ne!(w.rt.state.scripts.saved[0].source, "print('Tea');");
    let mut redo = KeyEvent::from(Key::Command('z'));
    redo.mods = Mods::CMD | Mods::SHIFT;
    w.rt.key(redo);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.scripts.saved[0].source, "print('Tea');");
    w.shortcut('f');
    w.keys("Tea\n");
    let e = w.rt.state.scripts.editor.as_ref().unwrap();
    assert_eq!(
        &e.source.text[e.source.range().0..e.source.range().1],
        "Tea"
    );
    w.rename_script();
    w.shortcut('a');
    w.keys("Monthly Report");
    w.script_menu("script-copy");
    w.rt.update(|_, tx| tx.focus_in("script-code", "input", false));
    w.rt.frame(FRAME);
    w.shortcut('a');
    w.press(Key::Backspace);
    w.shortcut('v');
    assert_eq!(w.rt.state.scripts.saved[0].source, "print('Tea');");
    w.rt.click("script-done");
    assert_eq!(w.rt.state.project().active, active);
    assert!(w.rt.state.scripts.editor.is_none());
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    w.script_menu("script-edit");
    assert_eq!(w.rt.state.scripts.saved[0].name, "Monthly Report");
    assert_eq!(
        w.rt.state.scripts.editor.as_ref().unwrap().source.text,
        "print('Tea');"
    );
    let tree = w.rt.accessibility_tree();
    let labels = tree
        .nodes
        .iter()
        .filter_map(|(_, node)| node.label())
        .collect::<Vec<_>>();
    assert!(labels.contains(&"JavaScript") && labels.contains(&"Run") && labels.contains(&"Done"));
    w.press(Key::Escape);
    assert_eq!(
        w.cli(&["run", "--eval", "print('Tea');"], None).unwrap(),
        "Tea\n"
    );
}

#[test]
fn script_editor_keeps_valid_names_drafts_and_cell_selection() {
    let mut w = Window::open();
    w.script_menu("script-new");
    w.rename_script();
    w.shortcut('a');
    w.keys("Report");
    w.script_menu("script-new");
    let previous_name = w.rt.state.scripts.saved[1].name.clone();
    w.rename_script();
    w.shortcut('a');
    w.keys("report");
    assert!(
        w.rt.state
            .script_name_error()
            .unwrap()
            .contains("already in use")
    );
    assert_eq!(w.rt.state.scripts.saved[1].name, previous_name);
    w.rt.update(|s, tx| {
        s.scripts
            .editor
            .as_mut()
            .unwrap()
            .source
            .insert("// Keep this draft.\n");
        s.save_script(tx);
    });
    let saved = w.rt.state.scripts.saved[1].source.clone();
    assert!(
        w.agent(
            "write_cells",
            json!({"table":"Revenue","start":"B2","rows":[[7]]})
        )
        .is_err()
    );
    w.rt.update(|s, tx| s.switch_project(s.current, tx));
    w.rt.frame(FRAME);
    assert!(w.rt.state.scripts.editor.is_none());
    assert_eq!(w.rt.state.scripts.saved[1].source, saved);
    let (x, y) = w.at("table-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 40.0, y);
    w.rt.frame(FRAME);
    assert!(!w.rt.state.available("script-new"));
    w.rt.pointer_up(x + 40.0, y);
}

#[test]
fn script_editor_older_libraries_open_without_scripts() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.script_menu("script-new");
    w.rt.click("script-done");
    w.rt.frame(1.0);
    drop(w);
    let mut old: Json =
        serde_json::from_str(&std::fs::read_to_string(file.path()).unwrap()).unwrap();
    old.as_object_mut().unwrap().remove("scripts");
    old["version"] = json!(persistence::VERSION - 1);
    std::fs::write(file.path(), old.to_string()).unwrap();
    let w = file.open();
    assert!(w.rt.state.scripts.saved.is_empty());
    assert_eq!(w.rt.state.project().tables[0].name, "Revenue");
}

#[test]
fn script_editor_find_repeats_without_editing_and_reveals_the_match() {
    let mut w = Window::open();
    w.script_menu("script-new");
    let source = format!("print(1); print(1);\n{}", "// padding\n".repeat(80));
    w.rt.update(|s, tx| {
        let e = s.scripts.editor.as_mut().unwrap();
        e.source = TextEdit::new(&source);
        e.source.set_caret(source.len());
        s.save_script(tx);
        tx.scroll_to_instant("script-code/scroll", 0.0, 10000.0);
    });
    w.rt.frame(FRAME);
    assert!(w.rt.scroll_offset_f64("script-code/scroll").unwrap().1 > 500.0);
    w.shortcut('f');
    w.keys("missing\n");
    w.shortcut('a');
    w.keys("1\n\n");
    assert_eq!(w.rt.state.scripts.saved[0].source, source);
    assert_eq!(
        w.rt.state.scripts.editor.as_ref().unwrap().source.range().0,
        source.rfind('1').unwrap()
    );
    assert!(w.rt.scroll_offset_f64("script-code/scroll").unwrap().1 < 20.0);
    let all = w.rt.elements();
    assert!(
        all.iter()
            .any(|e| e.text.as_deref() == Some("Match 2 of 2."))
    );
    assert!(
        all.iter()
            .any(|e| e.key.as_deref() == Some("script-find") && e.focused)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn script_editor_copy_instructions_run_after_closing() {
    let mut w = Window::open();
    w.script_menu("script-new");
    w.shortcut('a');
    let source = "canvas.table('Revenue').cell('B2').value = 7;";
    w.keys(source);
    w.script_menu("script-copy");
    let all = w.rt.elements();
    let executable = std::env::current_exe().unwrap();
    let quoted = format!("'{}'", executable.to_str().unwrap().replace('\'', "'\\''"));
    assert!(all.iter().any(|e| e.text.as_deref().is_some_and(|text| {
        text.contains(&format!("pbpaste | {quoted} --canvas run -")) && text.contains("Close")
    })));
    w.rt.click("script-done");
    w.cli(&["run", "-"], Some(source)).unwrap();
    assert_eq!(w.input(0, 1, 1), "7");
}

#[cfg(target_os = "macos")]
#[test]
fn script_runner_agents_start_read_output_and_undo() {
    let mut w = Window::open();
    let id = w.saved_script("canvas.table('Revenue').cell('B2').value = 7;\nprint(7);");
    let list = w.cli(&["call", "list_scripts"], None).unwrap();
    let list: Json = serde_json::from_str(&list).unwrap();
    assert_eq!(list["scripts"][0]["id"], id);
    assert_eq!(list["scripts"][0]["name"], "Script 1");
    assert_eq!(
        w.agent("run_script", json!({"script":id})).unwrap()["running"],
        true
    );
    w.finish_script();
    let output = w.agent("read_script_output", json!({})).unwrap();
    assert_eq!(output["output"], "7\nFinished.\n");
    assert!(output["error"].is_null());
    assert_eq!(w.input(0, 1, 1), "7");
    assert!(w.rt.state.scripts.editor.is_none());
    assert!(
        w.agent(
            "write_cells",
            json!({"table":"Revenue","start":"C2","rows":[[8]]})
        )
        .is_ok()
    );
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(w.input(0, 1, 1), "$4800");
    w.script_menu("script-edit");
    assert_eq!(
        w.agent("read_script_output", json!({})).unwrap()["output"],
        "7\nFinished.\n"
    );
    w.rt.click("script-done");
}

#[cfg(target_os = "macos")]
#[test]
fn script_runner_agents_locate_errors_and_keep_completed_edits() {
    let mut w = Window::open();
    w.saved_script(
        "canvas.table('Revenue').cell('B2').value = 9;\nprint('Before');\ncanvas.table('Missing');",
    );
    w.agent("run_script", json!({"script":"script 1"})).unwrap();
    w.finish_script();
    let output = w.agent("read_script_output", json!({})).unwrap();
    assert_eq!(output["error"]["line"], 3);
    assert!(output["output"].as_str().unwrap().starts_with("Before\n"));
    assert_eq!(w.input(0, 1, 1), "9");
    w.agent("resolve_script", json!({"keep":true})).unwrap();
    assert!(
        w.agent("run_script", json!({"script":"Missing"}))
            .unwrap_err()
            .contains("list_scripts")
    );
    assert!(w.agent("stop_script", json!({})).is_ok());
}

#[cfg(target_os = "macos")]
#[test]
fn fa5_script_runner_agents_stop_an_endless_loop_without_losing_source() {
    let mut w = Window::open();
    let stop = agent::tools_for(&w.rt.state.agents)
        .into_iter()
        .find(|t| t["name"] == "stop_script")
        .unwrap();
    let description = stop["description"].as_str().unwrap();
    assert!(description.contains("Keep Changes") && description.contains("Undo Changes"));
    let source = "while (true) {} canvas.table('Revenue').cell('B2').value = 999;";
    let id = w.saved_script(source);
    for escape in [false, true] {
        w.agent("run_script", json!({"script":id})).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(
            w.agent("read_script_output", json!({})).unwrap()["running"],
            true
        );
        w.keys("Ignored");
        if escape {
            w.press(Key::Escape);
        } else {
            w.agent("stop_script", json!({})).unwrap();
        }
        w.finish_script();
        let output = w.agent("read_script_output", json!({})).unwrap();
        assert!(
            output["error"]["message"]
                .as_str()
                .unwrap()
                .contains("stopped")
        );
        assert_eq!(w.rt.state.scripts.saved[0].source, source);
        assert_eq!(w.input(0, 1, 1), "$4800");
        assert!(w.rt.state.scripts.editor.is_none());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn script_runner_agents_limit_output_and_validate_before_starting() {
    let mut w = Window::open();
    let id = w.saved_script("print('x'.repeat(32769));");
    assert!(
        w.agent("run_script", json!({"script":id,"extra":true}))
            .is_err()
    );
    assert!(!w.rt.state.scripts.running());
    w.agent("run_script", json!({"script":id})).unwrap();
    w.finish_script();
    let output = w.agent("read_script_output", json!({})).unwrap();
    assert!(output["output"].as_str().unwrap().len() < 1000);
    assert!(
        output["error"]["message"]
            .as_str()
            .unwrap()
            .contains("output is full")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn script_runner_agents_reject_nested_runs_without_claiming_success() {
    let mut w = Window::open();
    let id = w.saved_script("tool('run_script', {script:'Script 1'}); print('Unreachable');");
    w.agent("run_script", json!({"script":id})).unwrap();
    w.finish_script();
    let output = w.agent("read_script_output", json!({})).unwrap();
    assert!(
        output["error"]["message"]
            .as_str()
            .unwrap()
            .contains("already running")
    );
    assert!(!output["output"].as_str().unwrap().contains("Unreachable"));
}

#[cfg(target_os = "macos")]
#[test]
fn script_runner_agents_closing_keeps_current_partial_output_not_old_success() {
    let mut w = Window::open();
    let id = w.saved_script("print('Old');");
    w.agent("run_script", json!({"script":id})).unwrap();
    w.finish_script();
    let id = w.saved_script("print('Partial'); while (true) {}");
    w.agent("run_script", json!({"script":id})).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while w.agent("read_script_output", json!({})).unwrap()["output"] == "" {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    w.rt.click("script-done");
    let output = w.agent("read_script_output", json!({})).unwrap();
    assert_eq!(output["script"], id);
    assert!(output["output"].as_str().unwrap().starts_with("Partial\n"));
    assert!(
        output["error"]["message"]
            .as_str()
            .unwrap()
            .contains("stopped")
    );
    assert_eq!(output["running"], false);
}

#[cfg(target_os = "macos")]
#[test]
fn script_panel_runs_with_the_keyboard_and_shows_error_lines() {
    let mut w = Window::open();
    w.script_menu("script-new");
    assert!(w.rt.find("script-find").is_none());
    w.shortcut('a');
    w.keys("print(7);");
    w.shortcut('r');
    w.finish_script();
    assert!(w.rt.state.scripts.editor.is_some());
    assert!(
        w.rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("7\nFinished.\n"))
    );
    w.shortcut('a');
    w.keys("print('Before');\ncanvas.table('Missing');");
    w.rt.click("script-run");
    w.finish_script();
    assert_eq!(
        w.rt.state
            .scripts
            .editor
            .as_ref()
            .unwrap()
            .error
            .as_ref()
            .unwrap()
            .0,
        2
    );
    assert!(
        w.rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("script-output"))
    );
}

#[test]
fn script_panel_lists_rename_duplicate_delete_and_recover_documents() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.script_menu("script-new");
    w.rename_script();
    w.shortcut('a');
    w.keys("Report\n");
    let id = w.rt.state.scripts.saved[0].id;
    w.menu(&format!("script-edit-{id}"), "duplicate");
    let copy = w.rt.state.scripts.editor.as_ref().unwrap().id;
    assert_eq!(w.rt.state.scripts.saved[1].name, "Report Copy");
    w.menu(&format!("script-edit-{copy}"), "delete");
    assert!(w.rt.state.scripts.saved[1].deleted);
    w.shortcut('z');
    assert!(!w.rt.state.scripts.saved[1].deleted);
    w.menu(&format!("script-edit-{copy}"), "delete");
    w.rt.click("script-done");
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    w.script_menu("script-edit");
    w.rt.click(&format!("script-recover-{copy}"));
    assert!(!w.rt.state.scripts.saved[1].deleted);
}

#[test]
fn script_panel_has_equal_margins_and_fills_the_available_height() {
    for (width, height) in [(1330.0, 740.0), (740.0, 440.0)] {
        let mut w = Window::open();
        w.rt.set_viewport((width, height), 2.0);
        w.rt.frame(FRAME);
        w.script_menu("script-new");
        let all = w.rt.elements();
        let rect = |key| {
            all.iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap()
                .rect
        };
        let [x, y, pw, ph] = rect("script-panel");
        assert!((x - y).abs() < 1.0 && (width - x - pw - x).abs() < 1.0);
        assert!((height - y - ph - y).abs() < 1.0);
        let code = rect("script-code");
        let output = rect("script-output");
        assert!(output[1] - (code[1] + code[3]) < 12.0);
        assert!(output[1] + output[3] <= y + ph);
    }
}

#[test]
fn script_panel_delete_discards_an_empty_name_draft_and_keeps_saving() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.script_menu("script-new");
    let id = w.rt.state.scripts.saved[0].id;
    w.rename_script();
    w.shortcut('a');
    w.press(Key::Backspace);
    w.menu(&format!("script-edit-{id}"), "delete");
    w.rt.click("script-done");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert!(w.rt.state.scripts.saved[0].deleted);
    assert_eq!(w.rt.state.scripts.saved[0].name, "Script 1");
}

#[cfg(target_os = "macos")]
#[test]
fn script_panel_escape_on_buttons_stops_and_output_accepts_keyboard_paging() {
    let mut w = Window::open();
    w.script_menu("script-new");
    w.shortcut('a');
    w.keys("while (true) {}");
    w.shortcut('r');
    w.rt.update(|_, tx| tx.focus("script-stop", true));
    w.rt.frame(FRAME);
    w.press(Key::Escape);
    w.finish_script();
    assert!(w.rt.state.scripts.editor.is_some());
    w.rt.update(|s, tx| {
        s.scripts.editor.as_mut().unwrap().source = TextEdit::new(format!(
            "{}\nprint(Array.from({{length:60}}, (_,i)=>i).join('\\n'));",
            "// Source\n".repeat(60)
        ));
        s.save_script(tx);
        tx.focus_in("script-code", "input", false);
    });
    w.rt.frame(FRAME);
    w.shortcut('r');
    w.finish_script();
    w.rt.update(|_, tx| tx.focus("script-output", true));
    w.rt.frame(FRAME);
    let before = w.rt.scroll_offset_f64("script-output").unwrap().1;
    w.press(Key::PageUp);
    assert!(before > 100.0 && w.rt.scroll_offset_f64("script-output").unwrap().1 < before);
}

#[cfg(target_os = "macos")]
#[test]
fn script_guide_copies_readme_examples_that_run_in_the_native_model() {
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    for i in 0..11 {
        let before = w.rt.state.project().tables.clone();
        if i == 0 {
            w.shortcut('k');
            w.keys("Scripting Guide");
            w.press(Key::Enter);
        } else {
            w.choose("scripting-guide");
        }
        assert!(w.rt.find("scripting-guide").is_some());
        let copy = format!("guide-copy-{i}");
        w.rt.update(|_, tx| {
            tx.focus(copy.clone(), true);
            tx.scroll_into_view(copy.clone());
        });
        w.rt.frame(FRAME);
        w.press(if i % 2 == 0 {
            Key::Enter
        } else {
            Key::Text(" ".into())
        });
        let code = clipboard.text().unwrap().as_str().to_owned();
        assert!(
            include_str!("../../README.md").contains(code.as_str()),
            "{code}"
        );
        assert!(
            w.rt.state
                .project()
                .tables
                .iter()
                .zip(&before)
                .all(|(a, b)| a.same(b))
        );
        w.press(Key::Escape);
        w.saved_script(&code);
        w.choose("script-edit");
        w.shortcut('r');
        w.finish_script();
        let error = &w.rt.state.scripts.editor.as_ref().unwrap().error;
        assert!(error.is_none(), "{error:?} {code}");
        if i == 10 {
            let output = &w.rt.state.scripts.editor.as_ref().unwrap().output;
            assert!(output.trim_start().starts_with('['), "{output}");
        }
        w.rt.click("script-done");
    }
}

#[test]
fn script_guide_keeps_cell_drafts_and_returns_after_keyboard_scrolling() {
    for (quick, filtered) in [(false, false), (true, false), (true, true)] {
        let mut w = Window::open();
        if filtered {
            w.agent(
                "filter_table",
                json!({"table":"Revenue","filters":[{"column":"Channel","values":["Online"]}]}),
            )
            .unwrap();
        }
        w.rt.click("table-0-B2");
        w.keys("12");
        let selection = w.rt.state.input.range();
        let active = w.rt.state.project().active;
        let before = w.rt.state.project().tables[0].clone();
        if quick {
            w.shortcut('k');
            w.keys("Scripting Guide");
            w.press(Key::Enter);
        } else {
            w.choose("scripting-guide");
        }
        w.press(Key::PageDown);
        assert!(w.rt.scroll_offset_f64("scripting-guide-list").unwrap().1 > 0.0);
        w.keys("X");
        w.press(Key::Escape);
        assert!(w.rt.state.script_guide.is_none());
        assert!(w.rt.state.editing.is_some());
        assert_eq!(w.rt.state.input.text, "12");
        assert_eq!(w.rt.state.input.range(), selection);
        assert_eq!(w.rt.state.project().active, active);
        assert!(before.same(&w.rt.state.project().tables[0]));
        w.keys("3\n");
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "123");
    }
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("12");
    w.shortcut('k');
    w.press(Key::Escape);
    w.keys("3\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "123");
    w.rt.click("table-0-B3");
    w.keys("12");
    w.shortcut('k');
    w.keys("Bold");
    w.press(Key::Enter);
    assert!(w.rt.state.editing.is_none());
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(1, 2)),
        "12"
    );
    assert!(
        w.rt.state.project().tables[0]
            .sheet
            .style(Pos::new(1, 2))
            .bold
    );
}

#[cfg(target_os = "macos")]
#[test]
fn script_guide_keeps_script_and_name_drafts() {
    let mut w = Window::open();
    w.saved_script("print('Keep');");
    w.choose("script-edit");
    w.shortcut('a');
    let selection = w.rt.state.scripts.editor.as_ref().unwrap().source.range();
    w.choose("scripting-guide");
    w.shortcut('r');
    assert!(!w.rt.state.scripts.running());
    w.rt.click("guide-done");
    assert_eq!(
        w.rt.state.scripts.editor.as_ref().unwrap().source.text,
        "print('Keep');"
    );
    assert_eq!(
        w.rt.state.scripts.editor.as_ref().unwrap().source.range(),
        selection
    );
    w.rename_script();
    w.keys("Pending Name");
    let old = w.rt.state.scripts.saved[0].name.clone();
    w.choose("scripting-guide");
    assert!(w.rt.find("script-name").is_some());
    assert_eq!(w.rt.state.scripts.saved[0].name, old);
    w.rt.click("guide-done");
    w.press(Key::Enter);
    assert_eq!(w.rt.state.scripts.saved[0].name, "Pending Name");
    let mut w = Window::open();
    let old = w.rt.state.project().name.clone();
    w.choose("rename-canvas");
    w.keys("Budget Draft");
    let selection = w.rt.state.title.range();
    w.choose("scripting-guide");
    w.rt.click("guide-done");
    assert!(w.rt.state.renaming.is_some());
    assert_eq!(w.rt.state.title.text, "Budget Draft");
    assert_eq!(w.rt.state.title.range(), selection);
    assert_eq!(w.rt.state.project().name, old);
    w.keys(" Name\n");
    assert_eq!(w.rt.state.project().name, "Budget Draft Name");
    let store = super::persistence_tests::Workspace::new();
    let mut w = store.open();
    w.saved_script("print('Save');");
    w.choose("script-edit");
    w.rename_script();
    w.keys("Kept at Quit");
    w.choose("scripting-guide");
    assert_eq!(
        w.rt.request_quit(rune::QuitReason::User),
        rune::QuitResponse::Quit
    );
    drop(w);
    assert_eq!(store.open().rt.state.scripts.saved[0].name, "Kept at Quit");
}

#[test]
fn script_guide_keeps_caption_drafts_so_backspace_cannot_delete_the_table() {
    for quick in [false, true] {
        let mut w = Window::open();
        w.rt.click("table-0-title");
        w.choose("show-caption");
        w.choose("edit-caption");
        w.keys("Sales");
        if quick {
            w.shortcut('k');
            w.keys("Scripting Guide");
            w.press(Key::Enter);
        } else {
            w.choose("scripting-guide");
        }
        w.press(Key::Escape);
        w.press(Key::Backspace);
        w.press(Key::Enter);
        assert_eq!(w.rt.state.project().tables.len(), 2);
        assert_eq!(w.rt.state.project().tables[0].caption, "Sale");
    }
}

#[test]
fn script_guide_keeps_size_drafts_for_cancel_undo_and_quit() {
    for route in ["undo", "cancel", "guide", "quit"] {
        let store = super::persistence_tests::Workspace::new();
        let mut w = store.open();
        w.rt.click("table-0-B2");
        w.keys("42\n");
        let width = w.rt.state.project().tables[0].sheet.width(1);
        w.rt.click("inspector-toggle");
        w.reveal_control("column-width");
        w.rt.click("column-width");
        w.shortcut('a');
        w.keys("180");
        if route == "guide" || route == "quit" {
            w.choose("scripting-guide");
        } else {
            w.shortcut('k');
        }
        if route == "undo" {
            w.keys("Undo");
            w.press(Key::Enter);
            assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");
            assert_eq!(w.rt.state.project().tables[0].sheet.width(1), width);
        } else if route == "quit" {
            assert_eq!(
                w.rt.request_quit(rune::QuitReason::User),
                rune::QuitResponse::Quit
            );
            drop(w);
            assert_eq!(
                store.open().rt.state.project().tables[0].sheet.width(1),
                180.0
            );
        } else {
            w.press(Key::Escape);
            assert_eq!(w.rt.state.size_inputs[0].text, "180");
            w.press(Key::Enter);
            assert_eq!(w.rt.state.project().tables[0].sheet.width(1), 180.0);
            assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");
        }
    }
}

#[test]
fn script_guide_fits_windows_and_respects_locks_and_gestures() {
    for dark in [false, true] {
        for (width, height) in [(740.0, 440.0), (1330.0, 740.0)] {
            let rt = build().headless_runtime((width, height), Env::new(dark, 2.0));
            let mut w = Window { rt };
            w.rt.frame(FRAME);
            w.rt.set_system_screen_reader(true);
            w.choose("scripting-guide");
            let (rect, _) = w.rt.presented("scripting-guide").unwrap();
            assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= width);
            assert!(rect[1] >= view::BAR && rect[1] + rect[3] <= height);
            let done = w.rt.presented("guide-done").unwrap().0;
            assert!(done[1] + done[3] <= height);
            let tree = w.rt.accessibility_tree();
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.author_id() == Some("guide-copy-0")
                        && node.label() == Some("Copy Run and Output Example"))
            );
            w.press(Key::Escape);
        }
    }
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.choose("lock");
    w.choose("scripting-guide");
    assert!(w.rt.state.script_guide.is_some());
    assert!(!w.rt.state.available("add-table"));
    w.press(Key::Escape);
    let mut w = Window::open();
    let (x, y) = w.at("table-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 10.0, y + 8.0);
    w.rt.frame(FRAME);
    assert!(!w.rt.state.available("scripting-guide"));
    w.rt.update(|s, tx| s.act("scripting-guide", tx));
    assert!(w.rt.state.script_guide.is_none());
    w.rt.pointer_up(x + 10.0, y + 8.0);
    w.rt.frame(FRAME);
}

#[cfg(target_os = "macos")]
#[test]
fn script_menu_runs_named_scripts_and_quick_actions_show_their_output() {
    let mut w = Window::open();
    let id = w.saved_script("canvas.table('Revenue').cell('B2').value=7;print('Monthly report');");
    let action = format!("script:{}:{id}", w.rt.state.project().id);
    assert!(
        w.rt.state
            .actions()
            .iter()
            .any(|a| a.id == action && a.title == "Run Script 1")
    );
    w.script_menu(&action);
    w.finish_script();
    assert!(
        w.rt.state
            .scripts
            .editor
            .as_ref()
            .unwrap()
            .output
            .contains("Monthly report")
    );
    w.rt.click("script-done");
    w.script_menu("undo");
    assert_eq!(w.input(0, 1, 1), "$4800");
    w.shortcut('k');
    w.keys("Run Script 1");
    w.press(Key::Enter);
    w.finish_script();
    assert_eq!(w.input(0, 1, 1), "7");
    assert!(w.rt.state.scripts.editor.is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn script_menu_shortcuts_save_reopen_and_do_not_duplicate_on_copy_or_recovery() {
    let store = super::persistence_tests::Workspace::new();
    let mut w = store.open();
    let id: uuid::Uuid = w
        .saved_script("canvas.table('Revenue').cell('B2').value=7;")
        .parse()
        .unwrap();
    w.script_menu("script-edit");
    w.menu(&format!("script-edit-{id}"), "shortcut:1");
    assert_eq!(w.rt.state.scripts.saved[0].shortcut, 1);
    w.rt.click("script-done");
    w.wait_save();
    drop(w);
    let mut w = store.open();
    assert_eq!(w.rt.state.scripts.saved[0].shortcut, 1);
    w.rt.click("table-0-B2");
    let mut key = KeyEvent::from(Key::Command('1'));
    key.mods = Mods {
        cmd: true,
        ctrl: true,
        ..Default::default()
    };
    w.rt.key(key);
    w.rt.frame(FRAME);
    w.finish_script();
    assert_eq!(w.input(0, 1, 1), "7");
    w.menu(&format!("script-edit-{id}"), "duplicate");
    assert_eq!(w.rt.state.scripts.saved[1].shortcut, 0);
    let copy = w.rt.state.scripts.saved[1].id;
    w.menu(&format!("script-edit-{id}"), "delete");
    w.rt.click("script-done");
    w.rt.update(|s, tx| {
        s.edit_script(copy, tx);
        s.set_script_shortcut(copy, 1, tx);
    });
    w.rt.update(|s, tx| s.script_action(id, "recover", tx));
    assert_eq!(w.rt.state.scripts.saved[0].shortcut, 0);
    assert!(w.rt.state.agent_state_valid().is_ok());
}

#[cfg(target_os = "macos")]
#[test]
fn script_menu_stale_commands_preserve_drafts_and_cannot_run_on_another_canvas() {
    let mut w = Window::open();
    let id = w.saved_script("canvas.table('Revenue').cell('B2').value=7;");
    let action = format!("script:{}:{id}", w.rt.state.project().id);
    let command =
        w.rt.state
            .menu_items()
            .into_iter()
            .find(|i| i.item_id() == action)
            .unwrap();
    w.rt.click("table-0-C3");
    w.keys("Draft");
    w.rt.update(|s, tx| {
        command.invoke(s, tx);
    });
    assert!(!w.rt.state.scripts.running() && w.rt.state.editing.is_some());
    w.press(Key::Enter);
    assert_eq!(w.input(0, 2, 2), "Draft");
    w.menu("project-0", "duplicate");
    w.rt.update(|s, tx| {
        command.invoke(s, tx);
    });
    assert!(!w.rt.state.scripts.running());
    assert_eq!(w.input(0, 1, 1), "$4800");
}

#[cfg(target_os = "macos")]
#[test]
fn script_menu_filter_drafts_block_shortcuts_and_stale_native_commands() {
    let mut w = Window::open();
    let id: uuid::Uuid = w
        .saved_script("canvas.table('Revenue').cell('B2').value=7;")
        .parse()
        .unwrap();
    w.rt.update(|s, tx| s.set_script_shortcut(id, 1, tx));
    let action = format!("script:{}:{id}", w.rt.state.project().id);
    let command =
        w.rt.state
            .menu_items()
            .into_iter()
            .find(|i| i.item_id() == action)
            .unwrap();
    w.menu("table-0-col-1", "filter-more:1");
    w.rt.click("filter-test");
    w.pick("Between");
    w.rt.frame(FRAME);
    w.keys("$2000");
    w.rt.click("filter-value-1");
    w.keys("5000");
    assert!(
        !w.rt
            .state
            .menu_items()
            .iter()
            .find(|i| i.item_id() == action)
            .unwrap()
            .is_enabled()
    );
    let mut key = KeyEvent::from(Key::Command('1'));
    key.mods = Mods {
        cmd: true,
        ctrl: true,
        ..Default::default()
    };
    w.rt.key(key);
    w.rt.frame(FRAME);
    w.rt.update(|s, tx| {
        command.invoke(s, tx);
    });
    assert!(!w.rt.state.scripts.running() && w.rt.state.scripts.editor.is_none());
    assert_eq!(w.rt.state.sift.read().unwrap().1[0], "$2000");
    assert_eq!(w.input(0, 1, 1), "$4800");
    w.rt.update(|_, tx| tx.focus("filter-add", true));
    w.rt.frame(FRAME);
    assert!(
        !w.rt
            .state
            .menu_items()
            .iter()
            .find(|i| i.item_id() == action)
            .unwrap()
            .is_enabled()
    );
    w.rt.update(|s, tx| {
        command.invoke(s, tx);
    });
    assert!(!w.rt.state.scripts.running());
    w.menu("project-0", "duplicate");
    w.rt.click("table-0-B2");
    let other = format!("script:{}:{id}", w.rt.state.project().id);
    assert!(
        w.rt.state
            .menu_items()
            .iter()
            .find(|i| i.item_id() == other)
            .unwrap()
            .is_enabled()
    );
    w.rt.update(|s, tx| s.switch_project(0, tx));
    w.rt.frame(FRAME);
    w.rt.click("filter-add");
    w.rt.click("table-0-B2");
    assert!(
        w.rt.state
            .menu_items()
            .iter()
            .find(|i| i.item_id() == action)
            .unwrap()
            .is_enabled()
    );
    w.rt.click("filter-test");
    w.pick("Greater than");
    w.rt.frame(FRAME);
    w.press(Key::Enter);
    w.rt.click("filter-test");
    w.pick("Between");
    w.rt.frame(FRAME);
    w.rt.click("filter-value-1");
    w.shortcut('a');
    w.keys("6000");
    w.rt.click("filter-test");
    w.pick("Greater than");
    w.rt.frame(FRAME);
    w.rt.update(|_, tx| tx.focus("filter-add", true));
    w.rt.frame(FRAME);
    w.rt.frame(FRAME);
    assert!(
        w.rt.state
            .menu_items()
            .iter()
            .find(|i| i.item_id() == action)
            .unwrap()
            .is_enabled()
    );
}

#[cfg(target_os = "macos")]
#[test]
fn script_menu_locked_selections_allow_reports_but_protect_actual_writes() {
    let mut w = Window::open();
    let read = w.saved_script("print(canvas.table('Revenue').cell('B2').value);");
    w.rt.click("table-0-B2");
    w.rt.update(|s, tx| s.act("lock", tx));
    w.rt.frame(FRAME);
    let action = format!("script:{}:{read}", w.rt.state.project().id);
    w.script_menu(&action);
    w.finish_script();
    assert!(
        w.rt.state
            .scripts
            .editor
            .as_ref()
            .unwrap()
            .output
            .contains("4800")
    );
    w.rt.click("script-done");
    let write = w.saved_script("canvas.table('Revenue').cell('B2').value=7;");
    w.script_menu(&format!("script:{}:{write}", w.rt.state.project().id));
    w.finish_script();
    assert!(
        w.rt.state
            .scripts
            .editor
            .as_ref()
            .unwrap()
            .error
            .as_ref()
            .unwrap()
            .1
            .contains("locked")
    );
    assert_eq!(w.input(0, 1, 1), "$4800");
    for code in [
        "tool('sort_table',{table:'Revenue',by:[{column:'B'}]});",
        "tool('filter_table',{table:'Revenue',filters:[{column:'B',test:'More',values:['10000']}]});",
    ] {
        w.rt.click("script-done");
        let id = w.saved_script(code);
        w.script_menu(&format!("script:{}:{id}", w.rt.state.project().id));
        w.finish_script();
        assert!(
            w.rt.state
                .scripts
                .editor
                .as_ref()
                .unwrap()
                .error
                .as_ref()
                .unwrap()
                .1
                .contains("locked")
        );
        assert_eq!(w.input(0, 1, 1), "$4800");
        assert!(w.rt.state.project().tables[0].filter.is_none());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn script_one_step_undo_redo_restores_all_edits_and_created_tables() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let id = w.saved_script("const t=canvas.table('Revenue'); t.cell('B2').value=7; t.cell('C2').value=8; canvas.addTable('Archive', [['Name'],['Tea']]);");
    w.agent("run_script", json!({"script":id})).unwrap();
    w.finish_script();
    let item =
        w.rt.state
            .menu_items()
            .into_iter()
            .find(|i| i.item_id() == "undo")
            .unwrap();
    assert_eq!(item.title(), "Undo Script “Script 1”");
    w.script_menu("undo");
    assert_eq!([w.input(0, 1, 1), w.input(0, 2, 1)], ["$4800", "$1900"]);
    assert_eq!(w.rt.state.project().tables.len(), 2);
    w.script_menu("redo");
    assert_eq!([w.input(0, 1, 1), w.input(0, 2, 1)], ["7", "8"]);
    assert_eq!(w.rt.state.project().tables.len(), 3);
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().tables.len(), 3);
}

#[cfg(target_os = "macos")]
#[test]
fn script_one_step_failure_requires_keep_or_undo_and_blocks_other_canvases() {
    for keep in [false, true] {
        let mut w = Window::open();
        w.menu("project-0", "duplicate");
        let other = w.rt.state.projects[0].tables[0].id.to_string();
        let id = w.saved_script("const t=canvas.table('Revenue'); t.cell('B2').value=9; t.cell('C2').value=10; throw new Error('Stopped');");
        w.agent("run_script", json!({"script":id})).unwrap();
        w.finish_script();
        assert_eq!(
            w.agent("read_script_output", json!({})).unwrap()["needs_choice"],
            true
        );
        assert!(
            w.agent(
                "write_cells",
                json!({"table":other,"start":"B2","rows":[[88]]})
            )
            .is_err()
        );
        assert_eq!(w.rt.request_close(), rune::CloseResponse::Defer);
        w.agent("resolve_script", json!({"keep":keep})).unwrap();
        assert!(!w.rt.state.history.grouped());
        assert_eq!(w.input(0, 1, 1), if keep { "9" } else { "$4800" });
        assert!(w.rt.state.scripts.editor.is_none());
        if keep {
            w.shortcut('z');
            assert_eq!([w.input(0, 1, 1), w.input(0, 2, 1)], ["$4800", "$1900"]);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn script_one_step_failure_keeps_files_waiting_until_its_changes_are_undone() {
    let folder = persistence_tests::Workspace::new();
    let fruit = folder.path().with_file_name("Fruit.csv");
    std::fs::write(&fruit, "Item,Price\nTea,4\n").unwrap();
    let mut w = Window::open();
    let id = w.saved_script("canvas.table('Revenue').cell('B2').value=9; throw new Error('No');");
    w.agent("run_script", json!({"script":id})).unwrap();
    w.finish_script();
    w.rt.update(|s, tx| s.open_documents(&[fruit], tx));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables.len(), 2);
    assert_eq!(
        w.rt.state.said.as_ref().unwrap().message,
        "Fruit.csv opens after you choose Keep Changes or Undo Changes."
    );
    w.rt.click("script-revert");
    w.rt.frame(FRAME);
    assert_eq!(w.input(0, 1, 1), "$4800");
    assert_eq!(w.rt.state.project().tables[2].name, "Fruit");
}

#[cfg(target_os = "macos")]
#[test]
fn script_one_step_panel_recovery_and_no_op_runs_preserve_undo() {
    let mut w = Window::open();
    w.script_menu("script-new");
    w.shortcut('a');
    w.keys("canvas.table('Revenue').cell('B2').value=6; throw new Error('Stopped');");
    w.shortcut('r');
    w.finish_script();
    assert!(w.rt.state.scripts.choice);
    w.rt.click("script-done");
    assert!(w.rt.state.scripts.editor.is_some());
    w.rt.click("script-revert");
    assert_eq!(w.input(0, 1, 1), "$4800");
    w.rt.click("script-done");
    w.agent(
        "write_cells",
        json!({"table":"Revenue","start":"B2","rows":[[5]]}),
    )
    .unwrap();
    let id = w.saved_script("print('No changes');");
    w.agent("run_script", json!({"script":id})).unwrap();
    w.finish_script();
    w.shortcut('z');
    assert_eq!(w.input(0, 1, 1), "$4800");
}

#[cfg(target_os = "macos")]
#[test]
fn script_one_step_undo_is_named_for_the_script_but_not_while_typing() {
    let mut w = Window::open();
    let id = w.saved_script("canvas.table('Revenue').cell('B2').value=7; canvas.addTable('Archive', [['Name'],['Tea']]);");
    w.agent("run_script", json!({"script":id})).unwrap();
    w.finish_script();
    assert_eq!(w.item("undo").title(), "Undo Script “Script 1”");
    w.rt.click("table-0-C3");
    w.keys("Draft");
    assert_eq!(w.item("undo").title(), "Undo");
    w.press(Key::Enter);
    assert_eq!(w.input(0, 2, 2), "Draft");
    w.shortcut('z');
    assert_eq!(w.item("undo").title(), "Undo Script “Script 1”");
    w.rt.update(|s, tx| s.begin_rename(2, tx));
    w.shortcut('a');
    w.keys("Renamed");
    assert_eq!(w.item("undo").title(), "Undo");
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().tables[2].name, "Renamed");
    assert_eq!(w.input(0, 1, 1), "7");
}

#[cfg(target_os = "macos")]
#[test]
fn script_one_step_temporary_changes_preserve_existing_redo() {
    for exact in [false, true] {
        for failed in [false, true] {
            let mut w = Window::open();
            w.rt.update(|s, _| {
                s.project_mut().tables[0]
                    .sheet
                    .restyle(Rect::cell(B2), |style| style.format = Format::Percent)
            });
            w.agent(
            "write_cells",
            json!({"table":"Revenue","start":"B2","rows":[[if exact { json!(0.15) } else { json!("15%") }]]}),
        )
        .unwrap();
            w.agent(
                "write_cells",
                json!({"table":"Revenue","start":"C2","rows":[[8]]}),
            )
            .unwrap();
            w.shortcut('z');
            let member = if exact { "input" } else { "value" };
            let code = format!(
                "const r=canvas.table('Revenue').cell('B2');const before=r.{member};r.value=7;print(r.value);r.{member}=before;{}",
                if failed {
                    "throw new Error('Stopped');"
                } else {
                    ""
                }
            );
            let id = w.saved_script(&code);
            w.agent("run_script", json!({"script":id})).unwrap();
            w.finish_script();
            assert!(!w.rt.state.scripts.choice);
            assert_eq!(w.input(0, 1, 1), if exact { "0.15" } else { "15%" });
            assert!(w.rt.state.history.can_redo());
            let mut redo = KeyEvent::from(Key::Command('z'));
            redo.mods = Mods::CMD | Mods::SHIFT;
            w.rt.key(redo);
            w.rt.frame(FRAME);
            assert_eq!(w.input(0, 2, 1), "8");
        }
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
fn fx7_agents_reject_empty_iso_times_and_read_historical_timestamps() {
    let mut w = Window::open();
    w.rt.click("add-table");
    let name = w.rt.state.project().tables[2].name.clone();
    w.agent(
        "write_cells",
        json!({
            "table": name, "start": "A1",
            "rows": [["2026-03-01T", "1899-12-29T12:00", "1899-12-30T12:00", "12:00"]]
        }),
    )
    .unwrap();
    let p = w.rt.state.project();
    assert_eq!(
        p.results.value(2, Pos::new(0, 0)),
        crate::engine::Value::text("2026-03-01T")
    );
    assert_eq!(
        p.results.value(2, Pos::new(1, 0)),
        crate::engine::Value::Num(-0.5)
    );
    let read = w
        .agent(
            "read_table",
            json!({"table": name, "range": "A1:D1", "plain": true}),
        )
        .unwrap();
    assert_eq!(
        read["rows"],
        json!([[
            "2026-03-01T",
            "1899-12-29T12:00:00",
            "1899-12-30T12:00:00",
            "12:00:00"
        ]])
    );
}

#[cfg(target_os = "macos")]
#[test]
fn fx7_scripts_keep_an_iso_date_without_its_time_as_text() {
    let mut w = Window::open();
    let source = "const t=canvas.addTable('Historic',[['']],{header:false}); t.range('A1:D1').values=[['1899-12-29T12:00','2026-03-01T','1899-12-30T12:00','12:00']]; print(t.range('A1:D1').values);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "[[\"1899-12-29T12:00:00\",\"2026-03-01T\",\"1899-12-30T12:00:00\",\"12:00:00\"]]\n"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_fa4_calculated_units_survive_undo_and_reopening() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Times",
        &[
            ["Clock", "Span", "Amount", "Rate"],
            ["=TIME(1,30,0)", "=DURATION(0,0,2)", "=A2*24*50", "$50"],
            ["=A2+B2", "=A2-TIME(0,30,0)", "=A2*24*D2", ""],
            ["=B2+A2", "=B2*2", "", ""],
        ],
    );
    assert_eq!(
        w.rt.state.project().results.display(i, Pos::new(2, 1)),
        "75"
    );
    assert_eq!(
        w.rt.state.project().results.display(i, Pos::new(2, 2)),
        "$75.00"
    );
    let source =
        "const t=canvas.table('Times'); print(t.range('A2:C4').values, t.cell('C2').text);";
    let expected = "[[\"01:30:00\",\"2:00:00\",75],[\"03:30:00\",\"1:00:00\",75],[\"03:30:00\",\"4:00:00\",null]] 75\n";
    assert_eq!(w.cli(&["run", "--eval", source], None).unwrap(), expected);
    w.go(i, 0, 1);
    w.keys("=TIME(2,0,0)\n");
    assert_eq!(
        w.rt.state.project().results.display(i, Pos::new(2, 1)),
        "100"
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().results.display(i, Pos::new(2, 1)),
        "75"
    );
    w.run("redo");
    assert_eq!(
        w.rt.state.project().results.display(i, Pos::new(2, 1)),
        "100"
    );
    w.shortcut('z');
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.cli(&["run", "--eval", source], None).unwrap(), expected);
}

#[test]
fn fa4_general_numbers_keep_more_and_fewer_decimals_working() {
    let mut w = Window::open();
    let i = w.with_table("General", &[["Amount"], ["4.125"]]);
    w.rt.update(|s, _| {
        s.project_mut().tables[i]
            .sheet
            .restyle(Rect::cell(Pos::new(0, 1)), |s| {
                s.format = Format::Custom(Pattern::new("General"))
            });
        s.project_mut().recalculate();
    });
    w.go(i, 0, 1);
    w.act("more-decimals");
    assert_eq!(
        w.rt.state.project().results.display(i, Pos::new(0, 1)),
        "4.1250"
    );
    w.act("fewer-decimals");
    assert_eq!(
        w.rt.state.project().results.display(i, Pos::new(0, 1)),
        "4.125"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_fa4_fractional_values_copy_as_numbers() {
    let mut w = Window::open();
    let source = concat!(
        "canvas.addTable('Race', [['Clock','Copy','Words','Span','Other'],",
        "['=TIME(9,0,0)-DURATION(0,0,0,0,1.5)','','','=TIMEVALUE(\"00:00:01.5\")-TIME(0,0,0)',''],",
        "['','','','=DURATION(0,1,2,0,0,500)',''],",
        "['','','','=TIME(0,0,0)-TIMEVALUE(\"00:00:01.5\")',''],",
        "['','','','=TIME(1,0,0)-TIME(0,0,0)',''],",
        "['','','','=TIME(9,0,0)-TIME(9,45,0)',''],",
        "['','','','=DURATION(0,0,40)*52*5','']]);",
    );
    w.cli(&["run", "--eval", source], None).unwrap();
    w.agent(
        "format_cells",
        json!({"table":"Race","range":"C2","format":"Text"}),
    )
    .unwrap();
    w.agent(
        "format_cells",
        json!({"table":"Race","range":"E2:E7","format":"Duration"}),
    )
    .unwrap();
    let source = concat!(
        "const t=canvas.table('Race'); t.cell('B2').value=t.cell('A2').value; ",
        "t.cell('C2').value=t.cell('A2').value; ",
        "for (let r=2;r<=7;r++) t.cell('E'+r).value=t.cell('D'+r).value; ",
        "t.range('F2:H2').values=[['=COUNT(B2)','=COUNT(E2:E7)','=COUNT(C2)']]; t.cell('I2').value='=E5*2'; t.cell('J2').value='=DUR2HOURS(E7)'; ",
        "print(t.range('F2:H2').values,t.cell('B2').value,t.cell('E2').value,t.cell('E3').value,t.cell('E4').value,t.cell('E5').value,t.cell('E6').value,t.cell('I2').value,t.cell('E7').value,t.cell('J2').value);",
    );
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "[[1,6,0]] 08:59:58.5 0:00:01.5 26:00:00.5 -0:00:01.5 1:00:00 -0:45:00 2:00:00 10400:00:00 10400\n"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_fa4_unpadded_shift_clocks_keep_weekly_hours() {
    let mut w = Window::open();
    let source = concat!(
        "const rows=[['Start','End','Hours'],...Array.from({length:5},(_,i)=>",
        "['9:00:00','17:00:00','=B'+(i+2)+'-A'+(i+2)]),",
        "['Total','','=SUM(C2:C6)']]; ",
        "const t=canvas.addTable('Shifts',rows); print(t.cell('C7').value);"
    );
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "40:00:00\n"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn command_line_scripts_fa4_new_clocks_do_not_inherit_calendar_formats() {
    let mut w = Window::open();
    let source = "const t=canvas.addTable('Dates',[['Day'],['2026-01-05']]); t.cell('B2').value='09:30:00'; print(t.cell('B2').value);";
    assert_eq!(
        w.cli(&["run", "--eval", source], None).unwrap(),
        "09:30:00\n"
    );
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

#[test]
fn an_agent_adds_rows_at_the_end_of_a_table() {
    let mut w = Window::open();
    let add = |w: &mut Window, table: &str, rows: Json| {
        w.agent("add_rows", json!({"table": table, "rows": rows}))
    };
    let below = add(&mut w, "Summary", json!([["Tax", 90]])).unwrap();
    assert_eq!(
        (&below["range"], &below["size"]),
        (&json!("A7:B7"), &json!("A1:D7"))
    );

    // Above a footer, whose totals grow with it, and so does what is selected there.
    w.rt.click("table-0-B6");
    w.rt.update(|s, _| s.project_mut().tables[0].footer = true);
    let rows = json!([
        ["Partners", 1000, 400, "=B6-C6"],
        ["Print", 500, 100, "=B7-C7"]
    ]);
    let above = add(&mut w, "Revenue", rows).unwrap();
    assert_eq!(
        (&above["range"], &above["size"]),
        (&json!("A6:D7"), &json!("A1:D8"))
    );
    let project = w.rt.state.project();
    assert_eq!(project.tables[0].sheet.input(Pos::new(1, 7)), "=SUM(B2:B7)");
    assert_eq!(project.active, (0, Pos::new(1, 7)));
    assert_eq!(project.results.display(1, B2), "$12,000.00");

    // Empty rows are used before any are added, and count from then on.
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[1];
        (t.rows, t.footer) = (10, true);
        t.sheet.enter(Pos::new(1, 9), "=SUM(B2:B7)");
    });
    let within = add(&mut w, "Summary", json!([["Rent", 70]])).unwrap();
    assert_eq!(
        (&within["range"], &within["size"]),
        (&json!("A8:B8"), &json!("A1:D10"))
    );
    assert_eq!(w.input(1, 1, 9), "=SUM(B2:B8)");
    add(&mut w, "Summary", json!([["Food", 1], ["Fun", 2]])).unwrap();
    assert_eq!(w.input(1, 1, 10), "=SUM(B2:B10)");
    // Also if they reach a bit further than what is there.
    w.rt.update(|s, _| {
        let sheet = &mut s.project_mut().tables[1].sheet;
        (6..10).for_each(|row| sheet.clear(Rect::new(Pos::new(0, row), Pos::new(3, row))));
        sheet.enter(Pos::new(1, 10), "=SUM(B2:B7)");
    });
    add(&mut w, "Summary", json!([["Food", 1], ["Fun", 2]])).unwrap();
    assert_eq!(w.input(1, 1, 10), "=SUM(B2:B8)");

    for _ in 0..6 {
        w.shortcut('z');
    }
    let t = &w.rt.state.project().tables[0];
    assert_eq!((t.rows, t.sheet.input(Pos::new(1, 5))), (6, "=SUM(B2:B5)"));

    // Nothing there yet, and a range written from the bottom up.
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[1];
        t.sheet = Sheet::default();
        (t.rows, t.footer) = (6, true);
        t.sheet.enter(Pos::new(1, 5), "=SUM(B$2:B1)");
    });
    add(&mut w, "Summary", json!([["a", 10], ["b", 20], ["c", 30]])).unwrap();
    assert_eq!(w.input(1, 1, 5), "=SUM(B$3:B1)");
    assert_eq!(
        w.rt.state.project().results.display(1, Pos::new(1, 5)),
        "60"
    );
    // One of cells further down has nothing to do with it.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[1].rows = 12;
        p.tables[1].sheet.clear(Rect::cell(Pos::new(1, 5)));
        p.tables[1].sheet.enter(Pos::new(1, 11), "=SUM(B5:B7)");
    });
    // Neither with the free rows nor with the one that has to be added.
    add(&mut w, "Summary", json!(vec![[1, 1]; 9])).unwrap();
    assert_eq!(w.rt.state.project().tables[1].rows, 13);
    assert_eq!(w.input(1, 1, 12), "=SUM(B5:B7)");

    // A single row closes nothing.
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[1];
        (t.rows, t.sheet.header, t.footer) = (1, false, true);
    });
    for place in ["A2:B2", "A3:B3"] {
        let below = add(&mut w, "Summary", json!([["Lunch", 12]])).unwrap();
        assert_eq!(below["range"], place);
    }
}

#[test]
fn what_someone_copied_or_cut_survives_an_agent() {
    let mut w = Window::open();
    w.rt.update(|s, _| s.project_mut().tables[0].footer = true);
    let add = |w: &mut Window| {
        let args = json!({"table": "Revenue", "rows": [["Print", 1, null, "=B6-C6"]]});
        w.agent("add_rows", args).unwrap();
    };
    w.rt.click("table-1-D2");
    w.shortcut('x');
    add(&mut w);
    w.rt.click("table-1-D3");
    w.shortcut('v');
    let moved = [1, 2].map(|row| w.input(1, 3, row));
    assert_eq!(moved, ["", "=B2-C2"]);
    // Formulas stay formulas, also from the footer.
    w.rt.click("table-0-D7");
    w.shortcut('c');
    add(&mut w);
    w.rt.click("table-1-D4");
    w.shortcut('v');
    assert_eq!(w.input(1, 3, 3), "=B4-C4");
    // Cut cells that stand somewhere else by then have to be cut again, even if what is in their
    // old place looks the same.
    w.rt.update(|s, _| {
        let sheet = &mut s.project_mut().tables[0].sheet;
        let sum = crate::engine::Cell {
            input: "=B6-C6".into(),
            ..Default::default()
        };
        sheet.put(Pos::new(3, 7), sum);
    });
    let refused = |w: &mut Window| {
        w.rt.click("table-1-D5");
        w.shortcut('v');
        assert_eq!([w.input(0, 3, 7), w.input(0, 3, 8)], ["=B6-C6"; 2]);
        let notice = w.rt.state.notice.unwrap();
        assert!(notice.starts_with("The cut cells changed"), "{notice}");
    };
    w.rt.click("table-0-D8");
    w.shortcut('x');
    add(&mut w);
    refused(&mut w);
    // The same after going back and forth, and with rows that someone adds.
    w.shortcut('z');
    w.rt.click("table-0-D8");
    w.shortcut('x');
    w.act("redo");
    refused(&mut w);
    w.shortcut('z');
    w.rt.click("table-0-D8");
    w.shortcut('x');
    w.act("row-above");
    w.rt.update(|s, _| {
        let sheet = &mut s.project_mut().tables[0].sheet;
        sheet.enter(Pos::new(3, 7), "=B6-C6");
    });
    refused(&mut w);
    // Cells above them haven't moved.
    w.rt.click("table-0-A2");
    w.shortcut('x');
    add(&mut w);
    w.rt.click("table-1-D5");
    w.shortcut('v');
    assert_eq!([w.input(0, 0, 1), w.input(1, 3, 4)], ["", "Online"]);
}

#[test]
fn rows_stay_where_they_are_while_the_pointer_is_on_them() {
    let mut w = Window::open();
    w.rt.update(|s, _| s.project_mut().tables[0].footer = true);
    let args = json!({"table": "Revenue", "rows": [["Print", 1]]});
    let ((x, y), (to, _)) = (w.at("table-0-B6"), w.at("table-0-D6"));
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(to, y);
    w.rt.frame(FRAME);
    let busy = w.agent("add_rows", args.clone()).unwrap_err();
    assert!(busy.contains("in the middle of something"), "{busy}");
    w.rt.pointer_up(to, y);
    w.rt.frame(FRAME);
    w.agent("add_rows", args.clone()).unwrap();
    // The footer is still what is selected.
    let row = |row| Rect::new(Pos::new(1, row), Pos::new(3, row));
    assert_eq!(w.rt.state.project().range(), row(6));
    // Whatever is selected of a footer that is all there is to see, new rows don't join it, also
    // if they were there before and a filter hid them.
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[0];
        t.hidden_rows = (0..6).collect();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-row-6");
    w.agent("add_rows", args.clone()).unwrap();
    let row = |row| Rect::new(Pos::new(0, row), Pos::new(3, row));
    assert_eq!(w.rt.state.project().range(), row(7));
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.hidden_rows.clear();
        t.sheet.header = false;
        t.sheet.clear(Rect::new(Pos::new(0, 0), Pos::new(3, 6)));
        p.recalculate();
    });
    w.menu("table-0-col-0", "filter:0:filled");
    w.rt.click("table-0-row-7");
    let wrote = w.agent("add_rows", args.clone()).unwrap();
    assert_eq!(wrote["range"], "A1:B1");
    assert_eq!(w.rt.state.project().range(), row(7));
    // Too many rows change nothing.
    let args = json!({"table": "Revenue", "rows": vec![[1]; 2000]});
    let error = w.agent("add_rows", args).unwrap_err();
    assert!(error.contains("beyond"), "{error}");
    assert_eq!(w.rt.state.project().tables[0].rows, 8);
}

#[test]
fn a_whole_column_stays_one_when_its_only_visible_row_is_the_last() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.header = false;
        p.recalculate();
    });
    w.rt.click("table-0-col-1");
    let whole = |p: &Project| (p.active.1.row, p.far.map(|far| far.row));
    // Total is only in the last row.
    w.rt.update(|s, _| s.project_mut().filter_command("filter:0:5"));
    assert_eq!(whole(w.rt.state.project()), (5, Some(5)));
    w.rt.update(|s, _| s.project_mut().filter_command("filter-clear"));
    assert_eq!(whole(w.rt.state.project()), (0, Some(5)));
}

#[test]
fn an_agent_works_out_a_function_of_x() {
    let mut w = Window::open();
    let mut values = |args: Json| {
        let all = w.agent("evaluate_function", args)?;
        Ok::<_, String>(all["values"].clone())
    };
    let some = json!({"function": "y = -x^2 + 1/x", "x": [-2, 0, 0.5]});
    assert_eq!(
        values(some),
        Ok(json!([[-2, -4.5], [0, null], [0.5, 1.75]]))
    );
    let range = json!({"function": "2x", "from": 0, "to": 1, "count": 5});
    let expected = json!([[0, 0], [0.25, 0.5], [0.5, 1], [0.75, 1.5], [1, 2]]);
    assert_eq!(values(range), Ok(expected));
    let many = values(json!({"function": "x", "from": 0, "to": 1, "count": 5000}));
    assert_eq!(many.unwrap().as_array().unwrap().len(), 1000);
    for (args, says) in [
        (json!({"function": "sinus x", "x": [1]}), "isn’t a function"),
        (json!({"function": "x"}), "either the values of x"),
        (
            json!({"function": "x", "x": [1], "from": 0, "to": 1}),
            "either the values",
        ),
        (json!({"function": "x", "x": vec![1; 1001]}), "at most 1000"),
    ] {
        let error = values(args).unwrap_err();
        assert!(error.contains(says), "{error}");
    }
}

/// The frame of an object as an agent reads it.
fn frame(w: &mut Window, id: &str) -> [f64; 4] {
    let all = w.agent("list_canvases", json!({})).unwrap();
    let canvas = &all["canvases"][0];
    let items = canvas["tables"].as_array().unwrap().iter();
    let items = items.chain(canvas["objects"].as_array().unwrap());
    let found = items
        .clone()
        .find(|item| item["id"] == id || item["name"] == id);
    let frame = &found.unwrap()["frame"];
    ["x", "y", "width", "height"].map(|key| frame[key].as_f64().unwrap())
}

#[test]
fn an_agent_arranges_what_is_on_the_canvas() {
    let mut w = Window::open();
    let chart = w
        .agent("create_chart", json!({"table": "Revenue"}))
        .unwrap();
    let words = w
        .agent("create_text", json!({"text": "Sales this year"}))
        .unwrap();
    let (chart, words) = (chart["id"].as_str().unwrap(), words["id"].as_str().unwrap());
    let mut arrange = |args: Json| w.agent("arrange_objects", args);
    // First the size, then the place beside another object.
    arrange(json!({"objects": [chart], "width": 500, "height": 300, "next_to": "Summary", "side": "below"})).unwrap();
    arrange(json!({"objects": [words], "x": 10, "y": 700})).unwrap();
    let [x, y, _, tall] = frame(&mut w, "Summary");
    assert_eq!(frame(&mut w, chart), [x, y + tall + 32.0, 500.0, 300.0]);
    assert_eq!(frame(&mut w, words)[..2], [10.0, 700.0]);
    // One undo step each.
    w.shortcut('z');
    assert_ne!(frame(&mut w, words)[..2], [10.0, 700.0]);

    let tidy = json!({"objects": [chart, "Revenue", "Summary"], "tidy": true, "x": 0, "y": 0});
    w.agent("arrange_objects", tidy).unwrap();
    assert_eq!(frame(&mut w, chart)[..2], [0.0, 0.0]);
    assert_eq!(frame(&mut w, "Revenue")[..2], [532.0, 0.0]);
    let same = json!({"objects": ["Revenue", "Summary"], "align": "left"});
    w.agent("arrange_objects", same.clone()).unwrap();
    assert_eq!(frame(&mut w, "Revenue")[0], frame(&mut w, "Summary")[0]);

    for (args, says) in [
        (same, "Nothing changed"),
        (
            json!({"objects": ["Revenue"], "width": 900}),
            "as large as its cells",
        ),
        (
            json!({"objects": ["Revenue"], "next_to": "Revenue"}),
            "another object",
        ),
        (
            json!({"objects": ["Nowhere"], "x": 1}),
            "There is no object",
        ),
    ] {
        let error = w.agent("arrange_objects", args).unwrap_err();
        assert!(error.contains(says), "{error}");
    }
    w.agent(
        "arrange_objects",
        json!({"objects": [chart], "locked": true, "layer": "back"}),
    )
    .unwrap();
    let error = w
        .agent("arrange_objects", json!({"objects": [chart], "x": 9}))
        .unwrap_err();
    assert!(error.contains("locked"), "{error}");
    w.agent(
        "arrange_objects",
        json!({"objects": [chart], "locked": false, "x": 9}),
    )
    .unwrap();
    assert_eq!(frame(&mut w, chart)[0], 9.0);
}

#[test]
fn an_agent_adds_shapes_changes_their_look_and_deletes_objects() {
    let mut w = Window::open();
    let oval = json!({"kind": "oval", "text": "Goal", "fill": "Green", "x": 40, "y": 600, "width": 120, "height": 80});
    let oval = w.agent("create_shape", oval).unwrap();
    assert_eq!(
        (&oval["shape"], &oval["text"]),
        (&json!("Oval"), &json!("Goal"))
    );
    let error = w
        .agent("create_shape", json!({"kind": "arrow", "text": "No"}))
        .unwrap_err();
    assert!(error.contains("no text"), "{error}");
    let id = oval["id"].as_str().unwrap();
    w.agent(
        "change_object",
        json!({"object": id, "no_fill": true, "line": "Red", "line_width": 4}),
    )
    .unwrap();
    let c = w.rt.state.project().charts[0].clone();
    let spec = c.shape.unwrap();
    assert_eq!(
        (c.style.fill, spec.stroke, spec.width),
        (None, Some(Tint::Red), 4)
    );
    let error = w
        .agent("change_object", json!({"object": id, "opacity": 50}))
        .unwrap_err();
    assert!(error.contains("no description or opacity"), "{error}");

    let reply = w
        .agent("delete_objects", json!({"objects": [id, "Revenue"]}))
        .unwrap();
    assert_eq!(reply["deleted"], 2);
    assert!(
        reply["details"]
            .as_str()
            .unwrap()
            .contains("formulas still read it"),
        "{reply}"
    );
    let p = w.rt.state.project();
    assert_eq!((p.tables.len(), p.charts.len()), (1, 0));
    w.shortcut('z');
    let p = w.rt.state.project();
    assert_eq!((p.tables.len(), p.charts.len()), (2, 1));
    // In a batch as well.
    let calls = json!([{"tool": "create_shape", "arguments": {"kind": "line"}},
        {"tool": "delete_objects", "arguments": {"objects": ["Summary"]}}]);
    w.agent("edit", json!({"calls": calls})).unwrap();
    let p = w.rt.state.project();
    assert_eq!((p.tables.len(), p.charts.len()), (1, 2));
}

#[test]
fn the_guide_answers_with_the_command_and_its_shortcut() {
    let mut w = Window::open();
    for (question, command, shortcut) in [
        ("How do I merge cells?", "Table > Merge Cells", "⌃⌘M"),
        ("freeze the first row", "Table > Freeze First Row", "none"),
        ("export to Excel", "File > Export to Excel…", "none"),
        ("hide the inspector", "View > Show Inspector", "⌥⌘I"),
    ] {
        let reply = w.agent("app_help", json!({"question": question})).unwrap();
        let commands = reply["commands"].as_array().unwrap();
        let first: Vec<_> = commands.iter().take(3).collect();
        let found = first.iter().find(|c| c["command"] == command);
        let found = found.unwrap_or_else(|| panic!("{question}: {first:?}"));
        assert_eq!(found["shortcut"], shortcut);
        assert!(!reply["guide"].as_array().unwrap().is_empty(), "{question}");
    }
    let error = w
        .agent("app_help", json!({"question": "how do I"}))
        .unwrap_err();
    assert!(error.contains("what the question is about"), "{error}");
}

#[test]
fn an_agent_learns_what_is_wrong_and_what_a_change_looks_like() {
    let mut w = Window::open();
    let rows = json!([
        ["Item", "Total"],
        ["Hotel", 900],
        ["Food", "about 300"],
        ["Sum", "=SUMM(B2:B3)"]
    ]);
    w.agent(
        "create_table",
        json!({"name": "Trip", "rows": rows, "header_row": true}),
    )
    .unwrap();
    let mut check = |formula: &str| {
        w.agent(
            "check_formula",
            json!({"table": "Trip", "cell": "B4", "formula": formula}),
        )
        .unwrap()
    };
    let wrong = check("=SUMM(B2:B3)");
    assert_eq!(wrong["error"]["unknown_functions"], json!(["SUMM"]));
    // The heading is text as well, but not among the numbers.
    let total = check("=SUM(B1:B3)");
    assert_eq!(
        (&total["value"], &total["text_among_numbers"]),
        (&json!(900), &json!(["Trip::B3"]))
    );
    assert!(check("=LEN(\"SUMM(\")").get("text_among_numbers").is_none());

    let look = json!({"table": "Trip", "range": "B2:B3", "format": "Currency", "currency": "EUR", "decimals": 0});
    let reply = w.agent("format_cells", look).unwrap();
    assert_eq!(reply["now_shows"], json!({"B2": "€900", "B3": "about 300"}));
    let reply = w
        .agent("format_table", json!({"table": "Trip", "freeze_row": true}))
        .unwrap();
    assert_eq!(
        (&reply["now"]["freeze_row"], &reply["now"]["header_row"]),
        (&json!(true), &json!(true))
    );
    let empty = json!({"table": "Trip", "filters": [{"column": "Total", "test": "Filled"}]});
    w.agent("filter_table", empty).unwrap();
}

#[test]
fn an_agent_makes_charts_with_room_for_every_name_and_places_words() {
    let mut w = Window::open();
    let rows: Vec<_> = (0..11)
        .map(|n| {
            if n == 0 {
                json!(["Country", "People"])
            } else {
                json!([format!("Country {n}"), n])
            }
        })
        .collect();
    w.agent(
        "create_table",
        json!({"name": "People", "rows": rows, "header_row": true}),
    )
    .unwrap();
    let bars = w
        .agent("create_chart", json!({"table": "People", "kind": "Bar"}))
        .unwrap();
    assert_eq!(
        (&bars["frame"]["width"], &bars["frame"]["height"]),
        (&json!(520.0), &json!(390.0))
    );
    let id = bars["id"].as_str().unwrap();
    // A change of something else keeps the size.
    let same = w
        .agent("change_chart", json!({"chart": id, "title": "Ten"}))
        .unwrap();
    assert_eq!(same["frame"], bars["frame"]);
    let wide = w
        .agent("change_chart", json!({"chart": id, "width": 700}))
        .unwrap();
    assert_eq!(
        (&wide["frame"]["width"], &wide["frame"]["height"]),
        (&json!(700.0), &json!(390.0))
    );
    let words = w
        .agent(
            "create_text",
            json!({"text": "Q1 Review", "size": 40, "x": 12, "y": 900, "width": 400}),
        )
        .unwrap();
    let frame = &words["frame"];
    assert_eq!(
        (&frame["x"], &frame["y"], &frame["width"]),
        (&json!(12.0), &json!(900.0), &json!(400.0))
    );

    let two = json!({"objects": ["Revenue", "Summary", "People"], "tidy": true, "columns": 2, "x": 0, "y": 0});
    let placed = w.agent("arrange_objects", two).unwrap();
    let at = |i: usize| {
        (
            placed["objects"][i]["frame"]["x"].as_f64().unwrap(),
            placed["objects"][i]["frame"]["y"].as_f64().unwrap(),
        )
    };
    assert_eq!((at(0), at(1).1, at(2).0), ((0.0, 0.0), 0.0, 0.0));
    assert!(at(1).0 > 400.0 && at(2).1 > 200.0);
}
