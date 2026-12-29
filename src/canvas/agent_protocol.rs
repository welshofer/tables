//! MCP describes the existing replies; it does not change their representation.

use super::{Json, json, spoken};

pub(super) fn describe(mut tools: Vec<Json>) -> Vec<Json> {
    for tool in &mut tools {
        let name = tool["name"].as_str().unwrap().to_owned();
        let reads = tool["annotations"]["readOnlyHint"] == true
            && !matches!(name.as_str(), "open_canvas" | "read_script_output");
        let destructive = !reads
            && !matches!(
                name.as_str(),
                "add_rows"
                    | "create_table"
                    | "create_chart"
                    | "create_plot"
                    | "create_text"
                    | "create_shape"
                    | "create_canvas"
                    | "duplicate_canvas"
                    | "open_canvas"
                    | "stop_script"
            );
        let idempotent = reads
            || matches!(
                name.as_str(),
                "format_cells"
                    | "merge_cells"
                    | "group_table"
                    | "change_chart"
                    | "change_text"
                    | "change_object"
                    | "arrange_objects"
                    | "rename_canvas"
                    | "open_canvas"
                    | "delete_canvas"
                    | "stop_script"
                    | "resolve_script"
            );
        let title = spoken(Some(&name));
        tool["title"] = json!(title);
        tool["annotations"] = json!({"title":title,"readOnlyHint":reads,"destructiveHint":destructive,
            "idempotentHint":idempotent,"openWorldHint":false});
        if let Some(schema) = schema(&name) {
            tool["outputSchema"] = schema;
        }
    }
    tools
}

fn object(required: &[&str], properties: Json) -> Json {
    json!({"type":"object","required":required,"properties":properties,"additionalProperties":true})
}

fn array(items: Json) -> Json {
    json!({"type":"array","items":items})
}

fn schema(name: &str) -> Option<Json> {
    let text = json!({"type":"string"});
    let nullable_text = json!({"type":["string","null"]});
    let boolean = json!({"type":"boolean"});
    let integer = json!({"type":"integer"});
    let rows = array(array(json!({})));
    let id = json!({"type":"string","format":"uuid"});
    let error = object(&["line", "message"], json!({"line":integer,"message":text}));
    Some(match name {
        "list_canvases" => {
            let n = json!({"type":"number"});
            let frame = object(
                &["x", "y", "width", "height"],
                json!({"x":n,"y":n,"width":n,"height":n}),
            );
            let table = object(
                &["id", "name", "locked", "size", "used", "pivot_of", "frame"],
                json!({"id":id,"name":text,"locked":boolean,"size":text,"used":nullable_text,"pivot_of":nullable_text,"frame":frame}),
            );
            let item = object(
                &["id", "kind", "title", "summary", "frame"],
                json!({"id":id,"kind":text,"title":text,"summary":text,"frame":frame,"shape":text,"table":id,"range":text,
                    "series":nullable_text,"text":text,"size":{"type":["number","array"]},"bold":boolean,
                    "stacked":boolean,"values":boolean,"legend":boolean,"functions":array(text.clone()),
                    "x_range":array(json!({"type":"number"})),
                    "y_range":array(json!({"type":["number","null"]})),"file":text,
                    "description":text,"pixels":array(integer.clone()),"opacity":{"type":"number"},
                    "position":array(json!({"type":"number"}))}),
            );
            let canvas = object(
                &[
                    "id", "name", "open", "google", "charts", "objects", "tables",
                ],
                json!({"id":id,"name":text,"open":boolean,"google":boolean,
                    "charts":array(text),"objects":array(item),"tables":array(table)}),
            );
            object(&["canvases"], json!({"canvases":array(canvas)}))
        }
        "read_table" => {
            let sums = json!({"type":"object","additionalProperties":text});
            let level = object(
                &["column", "heading", "descending", "summaries"],
                json!({"column":text,"heading":text,"descending":boolean,"every":text,"summaries":sums}),
            );
            let group = object(
                &["name", "rows", "count", "collapsed", "summaries"],
                json!({"name":array(text.clone()),"rows":text,"count":integer,"collapsed":boolean,
                    "summaries":sums}),
            );
            let categories = object(
                &["on", "by", "groups"],
                json!({"on":boolean,"by":array(level),"groups":array(group),"more_groups":integer}),
            );
            object(
                &[
                    "id",
                    "name",
                    "canvas",
                    "size",
                    "used",
                    "header_row",
                    "header_column",
                    "footer_row",
                    "rows",
                ],
                json!({"id":id,"name":text,"canvas":text,"size":text,"used":nullable_text,
                "header_row":boolean,"header_column":boolean,"footer_row":boolean,"rows":rows,
                "headings":array(text.clone()),"range":text,"range_headings":array(text.clone()),"more":text,
                "inputs":{"type":"object","additionalProperties":{"type":"string"}},
                "styles":{"type":"object","description":"Sparse serialized Style objects, unchanged from the app.",
                    "additionalProperties":{"type":"object"}},
                "notes":{"type":"object","additionalProperties":{"type":"string"}},
                "merged":array(text.clone()),"categories":categories,
                "hidden_rows":array(integer),"hidden_columns":array(text.clone())}),
            )
        }
        "summarize_table" => object(
            &["id", "name", "rows", "left_out_total_row"],
            json!({"id":id,"name":text,"rows":rows,"left_out_total_row":{"type":["integer","null"]}}),
        ),
        "evaluate_function" => object(
            &["values"],
            json!({"values":{"type":"array","maxItems":1000,
            "items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":["number","null"]}}}}),
        ),
        "check_formula" => {
            let reference = object(
                &[],
                json!({"table":id,"name":text,"range":text,"reference":text,"error":text}),
            );
            object(
                &[
                    "table",
                    "cell",
                    "formula",
                    "value",
                    "display",
                    "format",
                    "references",
                ],
                json!({"table":id,"cell":text,"formula":text,"value":{},"display":text,
                    "format":{"type":["string","object"]},"references":array(reference),"warning":text,
                    "error":object(&["code","explanation"],json!({"code":text,"explanation":text,
                        "source":object(&["table","name","cell"],json!({"table":id,"name":text,"cell":text}))}))}),
            )
        }
        "find_cells" => object(
            &["matches", "more"],
            json!({"matches":array(object(&["canvas","table","name","cell","display","input","hidden"],
                json!({"canvas":id,"table":id,"name":text,"cell":text,"display":text,"input":text,"hidden":boolean}))),
                "more":{"type":"integer","minimum":0}}),
        ),
        "describe_functions" => object(
            &["functions"],
            json!({"functions":array(object(
            &["name","arguments","description","topic","example"],
            json!({"name":text,"arguments":text,"description":text,"topic":text,"example":text})))}),
        ),
        "list_scripts" => object(
            &["scripts"],
            json!({"scripts":array(object(&["id","name","source","deleted"],
            json!({"id":id,"name":text,"source":text,"deleted":boolean})))}),
        ),
        "read_script_output" => object(
            &["running", "script", "output", "error"],
            json!({"running":boolean,"script":{"type":["string","null"]},"output":text,"name":text,
                "needs_choice":boolean,"chunk":text,"error":{"anyOf":[error,{"type":"null"}]}}),
        ),
        "show_canvas" => object(
            &["id", "name", "width", "height", "overview", "mimeType"],
            json!({"id":id,"name":text,"width":{"type":"integer","minimum":200,"maximum":1600},
                "height":{"type":"integer","minimum":200,"maximum":1200},"overview":boolean,
                "mimeType":{"type":"string","enum":["image/png"]}}),
        ),
        _ => return None,
    })
}
