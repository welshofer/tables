//! Shell commands use the same tools and undo steps as agents.

use super::SERVICE;
use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use crate::engine::{Pos, delimited, parse as cell};
use crate::mcp;
use serde_json::{Value as Json, json};
use std::io::{self, IsTerminal, Read, Write};

#[cfg(target_os = "macos")]
#[path = "cli_interrupt.rs"]
pub(super) mod interrupt;

pub(super) const CLIENT: &str = "Command Line";
/// The most columns and rows that a table has.
const MOST: (usize, usize) = (MAX_TABLE_COLS as usize, MAX_TABLE_ROWS as usize);
/// The most bytes of standard input.
const LARGEST: u64 = 32 << 20;
const BAD_REPLY: &str = "Couldn’t read the app’s reply.";
const HELP: &str = "\
Usage: tables --canvas COMMAND

  list [--json]                    Show canvases and aligned table names and sizes.
  read TABLE [RANGE] [--tsv | --json | --markdown] [--formulas]
  write TABLE START [VALUE…]        Write a row, or read rows from standard input.
  add TABLE [VALUE…]                Add rows above the footer.
  create NAME [--canvas-name CANVAS] [--footer] [--no-header]
  call TOOL [JSON]                  Run a tool with a JSON object (default: {}).
  run [--one-step] FILE [ARGUMENT…]  Run JavaScript; - reads standard input.
  run [--one-step] --eval SCRIPT [ARGUMENT…]
  tools / help / --help             Describe tools or show this help.

Pipe CSV into write, add or create; --tsv selects TSV. With standard input,
--json selects JSON rows and output; with values it selects JSON output only.
Values enter as typed: numbers, dates, formulas, leading -. Use -- for literal
options. Terminals are refused. Empty input creates a blank table; write and
add need cells. Names prefer the open canvas; list --json gives exact ids.
Read is CSV by default, however large the table; --formulas returns inputs.
Edits show the table, range and formula results. Each edit is one undo step.
Edits are refused while you type; formula errors go to stderr. Completed edits exit 0.

Examples:
  tables --canvas read Revenue B2:D9 --formulas
  tables --canvas write Revenue B2 '=SUM(B3:B9)' 12 yes -4
  cat prices.csv | tables --canvas add Prices";

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Csv,
    Tsv,
    Json,
    Markdown,
}

enum Output {
    Json,
    List(bool),
    Edit(bool, bool),
    Cells(Format, bool),
}

enum Command {
    Text(String),
    Call(String, Json, Output),
    #[cfg(target_os = "macos")]
    Script(String, String, Vec<String>, bool),
}

type Failure = (i32, String);
type Printed = (Option<String>, Vec<String>);
type Input = io::Result<Option<String>>;

fn wrong(message: impl Into<String>) -> Failure {
    (2, message.into())
}

fn mark(on: bool, text: &str) -> &str {
    if on { text } else { "" }
}

fn text(value: &Json, key: &str) -> String {
    let value = value[key].as_str().unwrap_or_default();
    value.replace(['\r', '\n'], "\\n")
}

/// Text that Markdown shows as it is, such as `=A1*B1*C1`.
fn markdown(text: &str) -> String {
    let mut out = String::new();
    for c in text.replace("\r\n", "\n").chars() {
        match c {
            '\\' | '|' | '*' | '_' | '`' | '[' | ']' | '~' => out.extend(['\\', c]),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' | '\n' => out.push_str("<br>"),
            _ => out.push(c),
        }
    }
    out
}

fn entries(result: &Json, key: &str) -> Vec<String> {
    let mut lines = vec![];
    for (at, value) in result[key].as_object().into_iter().flatten() {
        let value = value.as_str().unwrap_or_default();
        lines.push(format!("{at}  {value}").replace(['\r', '\n'], "\\n"));
    }
    if let Some(more) = result[format!("more_{key}")].as_u64() {
        lines.push(format!("{more} more {key}."));
    }
    lines
}

fn parse(args: &[String], input: impl FnOnce() -> Input) -> Result<Command, Failure> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    if command == "run" {
        #[cfg(not(target_os = "macos"))]
        return Err((1, "JavaScript scripts need a Mac.".into()));
        #[cfg(target_os = "macos")]
        {
            let mut words = &args[1..];
            let one_step = words.first().is_some_and(|s| s == "--one-step");
            if one_step {
                words = &words[1..];
                if words.first().is_some_and(|s| s == "--one-step") {
                    return Err(wrong("Choose --one-step just once."));
                }
            }
            if words.first().is_some_and(|s| s == "--help") {
                return Ok(Command::Text(HELP.into()));
            }
            if words.first().is_some_and(|s| s == "--") {
                words = &words[1..];
            }
            let file = words
                .first()
                .ok_or_else(|| wrong("Give a script file, - or --eval."))?;
            let (source, file, rest) = if file == "--eval" {
                let source = words
                    .get(1)
                    .ok_or_else(|| wrong("Give a script after --eval."))?;
                (source.clone(), "<eval>".into(), &words[2..])
            } else if file == "-" {
                let source = input()
                    .map_err(|e| (1, format!("<stdin>:1: Couldn’t read the script: {e}.")))?
                    .ok_or_else(|| {
                        wrong("Pipe a script or redirect a file; don’t use a terminal.")
                    })?;
                (source, "<stdin>".into(), &words[1..])
            } else {
                let source = std::fs::read_to_string(file)
                    .map_err(|e| (1, format!("{file}:1: Couldn’t read the script: {e}.")))?;
                (source, file.clone(), &words[1..])
            };
            return Ok(Command::Script(source, file, rest.to_vec(), one_step));
        }
    }
    let (min, max) = match command {
        "help" | "--help" | "list" | "tools" => (0, 0),
        "read" | "call" => (1, 2),
        "write" => (2, usize::MAX),
        "add" => (1, usize::MAX),
        "create" => (1, 1),
        _ => return Err(wrong(format!("“{command}” isn’t a command."))),
    };
    let (mut format, mut formulas, mut canvas, mut footer, mut header) =
        (None, false, None, false, true);
    let (mut words, mut literal) = (vec![], false);
    let mut args = args.iter().skip(1);
    while let Some(arg) = args.next() {
        let word = arg.as_str();
        match word {
            _ if literal => words.push(word),
            "--" => literal = true,
            "--help" => return Ok(Command::Text(HELP.into())),
            "--tsv" | "--json" | "--markdown"
                if (matches!(command, "read" | "write" | "add" | "create")
                    || (command == "list" && word == "--json"))
                    && (word != "--markdown" || command == "read") =>
            {
                let chosen = match word {
                    "--tsv" => Format::Tsv,
                    "--json" => Format::Json,
                    _ => Format::Markdown,
                };
                if format.replace(chosen).is_some() {
                    return Err(wrong("Choose just one data format."));
                }
            }
            "--formulas" if command == "read" => formulas = true,
            "--footer" if command == "create" => footer = true,
            "--no-header" if command == "create" => header = false,
            "--canvas-name" if command == "create" => {
                canvas = Some(
                    args.next()
                        .ok_or_else(|| wrong("Give a canvas name after --canvas-name."))?,
                );
            }
            _ if word.starts_with("--") => {
                let message = format!("“{word}” isn’t an option. Use -- to enter it as a value.");
                return Err(wrong(message));
            }
            _ => words.push(word),
        }
    }
    if !(min..=max).contains(&words.len()) {
        let message = format!("“{command}” has missing or extra arguments.");
        return Err(wrong(message));
    }
    let format = format.unwrap_or(Format::Csv);
    let rows = |values: &[&str]| -> Result<Json, Failure> {
        let rows: Vec<Vec<Json>> = if !values.is_empty() {
            if format == Format::Tsv {
                return Err(wrong("Use data format options only with standard input."));
            }
            vec![values.iter().map(|v| json!(v)).collect()]
        } else {
            let text = input()
                .map_err(|e| (1, format!("Couldn’t read standard input: {e}.")))?
                .ok_or_else(|| wrong("Pipe rows or redirect a file; don’t use a terminal."))?;
            match format {
                Format::Json => serde_json::from_str(&text)
                    .map_err(|e| wrong(format!("Give a JSON list of rows: {e}.")))?,
                _ if text.strip_prefix('\u{feff}').unwrap_or(&text).is_empty() => vec![],
                _ => {
                    delimited::checked(&text, if format == Format::Tsv { '\t' } else { ',' }, MOST)
                        .map_err(wrong)?
                        .into_iter()
                        .map(|row| row.into_iter().map(Json::String).collect())
                        .collect()
                }
            }
        };
        if rows.len() > MOST.1 || rows.iter().any(|row| row.len() > MOST.0) {
            let (cols, rows) = MOST;
            let message = format!("A table has at most {cols} columns and {rows} rows.");
            return Err(wrong(message));
        }
        if rows.iter().flatten().any(|v| v.is_array() || v.is_object()) {
            return Err(wrong("A cell holds text, a number, true, false or null."));
        }
        if command != "create" && rows.iter().flatten().all(Json::is_null) {
            return Err(wrong("Give at least one cell to write."));
        }
        Ok(json!(rows))
    };
    let edit = Output::Edit(format == Format::Json, command == "create");
    let (tool, args, output) = match command {
        "help" | "--help" => return Ok(Command::Text(HELP.into())),
        "tools" => {
            let lines = (SERVICE.tools)()
                .iter()
                .map(|t| {
                    let about = text(t, "description").replace(['\r', '\n'], " ");
                    format!("{}\t{about}", text(t, "name"))
                })
                .collect::<Vec<_>>();
            return Ok(Command::Text(lines.join("\n")));
        }
        "list" => (
            "list_canvases",
            json!({}),
            Output::List(format == Format::Json),
        ),
        "read" => {
            // At once, so that nobody can change the table between two parts of it.
            let mut args = json!({"table": words[0], "all": true});
            if let Some(range) = words.get(1) {
                if cell::address(range.trim()).is_none() {
                    let message = format!("“{range}” isn’t a range. Use one like A1:D20.");
                    return Err(wrong(message));
                }
                args["range"] = json!(range);
            }
            ("read_table", args, Output::Cells(format, formulas))
        }
        "write" => {
            if !cell::address(words[1].trim()).is_some_and(|r| r.rect().is_single()) {
                let message = format!("“{}” isn’t a cell. Use one like B2.", words[1]);
                return Err(wrong(message));
            }
            (
                "write_cells",
                json!({"table": words[0], "start": words[1], "rows": rows(&words[2..])?}),
                edit,
            )
        }
        "add" => (
            "add_rows",
            json!({"table": words[0], "rows": rows(&words[1..])?}),
            edit,
        ),
        "create" => {
            let mut args = json!({"name": words[0], "rows": rows(&[])?, "header_row": header, "footer_row": footer});
            if let Some(canvas) = canvas {
                args["canvas"] = json!(canvas);
            }
            ("create_table", args, edit)
        }
        _ => {
            let tool = words[0];
            if !(SERVICE.tools)().iter().any(|t| t["name"] == tool) {
                let message = format!("“{tool}” isn’t a tool. See “tables --canvas tools”.");
                return Err(wrong(message));
            }
            let args: Json = serde_json::from_str(words.get(1).copied().unwrap_or("{}"))
                .map_err(|e| wrong(format!("The tool’s arguments aren’t valid JSON: {e}.")))?;
            if !args.is_object() {
                return Err(wrong("The tool’s arguments must be a JSON object."));
            }
            (tool, args, Output::Json)
        }
    };
    Ok(Command::Call(tool.into(), args, output))
}

fn reply(
    command: Command,
    mut call: impl FnMut(&str, &Json) -> Result<Json, String>,
    out: &mut impl Write,
    interrupted: &impl Fn() -> bool,
) -> Result<Printed, String> {
    #[cfg(not(target_os = "macos"))]
    let _ = out;
    let (tool, args, output) = match command {
        Command::Text(text) => return Ok((Some(text), vec![])),
        Command::Call(tool, args, output) => (tool, args, output),
        #[cfg(target_os = "macos")]
        Command::Script(source, file, args, one_step) => {
            return if one_step {
                script_one_step(&source, &file, &args, call, out, interrupted)
            } else {
                script(&source, &file, &args, call, out)
            };
        }
    };
    let result = call(&tool, &args)?;
    render(output, result)
}

#[cfg(target_os = "macos")]
fn script(
    source: &str,
    file: &str,
    args: &[String],
    mut call: impl FnMut(&str, &Json) -> Result<Json, String>,
    out: &mut impl Write,
) -> Result<Printed, String> {
    let setup = script_setup(args);
    let mut closed = false;
    let result = tables_macos_auth::javascript::run(&setup, source, |name, text| {
        if closed {
            return Err("The output pipe is closed.".into());
        }
        let args: Json = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if name != "print" {
            return call(name, &args).map(|r| r.to_string());
        }
        out.write_all(args["text"].as_str().unwrap_or_default().as_bytes())
            .and_then(|()| out.flush())
            .map_err(|e| {
                closed = e.kind() == io::ErrorKind::BrokenPipe;
                format!("Couldn’t print the result: {e}.")
            })?;
        Ok("null".into())
    });
    if !closed {
        result.map_err(|(line, message)| {
            let line = (line != 0).then(|| format!(":{line}")).unwrap_or_default();
            format!("{file}{line}: {}", message.replace(['\r', '\n'], " "))
        })?;
    }
    Ok((None, vec![]))
}

#[cfg(target_os = "macos")]
fn script_one_step(
    source: &str,
    file: &str,
    args: &[String],
    mut call: impl FnMut(&str, &Json) -> Result<Json, String>,
    out: &mut impl Write,
    interrupted: &impl Fn() -> bool,
) -> Result<Printed, String> {
    if interrupted() {
        return Err("The script was interrupted before it began.".into());
    }
    let started = call(
        "run_script_source",
        &json!({"source":source,"name":file,"args":args,"stream":true}),
    )?;
    let id = started["script"].clone();
    let mut stopping = false;
    loop {
        if interrupted() && !stopping {
            let _ = call("stop_script", &json!({"script":id}));
            stopping = true;
        }
        let result =
            call("read_script_output", &json!({"script":id,"consume":true})).map_err(|error| {
                let _ = call("stop_script", &json!({"script":id}));
                error
            })?;
        if result["script"] != id {
            return Err("Another script replaced this run. Check its output in the app.".into());
        }
        let running = result["running"] == true;
        let output = result["chunk"].as_str().ok_or(BAD_REPLY)?;
        if !output.is_empty() {
            if let Err(e) = out.write_all(output.as_bytes()).and_then(|()| out.flush()) {
                let _ = call("stop_script", &json!({"script":id}));
                return if interrupted() {
                    Err("The script was interrupted.".into())
                } else if e.kind() == io::ErrorKind::BrokenPipe {
                    Ok((None, vec![]))
                } else {
                    Err(format!("Couldn’t print the result: {e}."))
                };
            }
        }
        if !running {
            if result["error"].is_object() {
                let line = result["error"]["line"].as_u64().unwrap_or(0);
                let message = result["error"]["message"]
                    .as_str()
                    .unwrap_or("The script stopped.");
                let choice = if result["needs_choice"] == true {
                    " Choose Keep Changes or Undo Changes in the app, or call resolve_script."
                } else {
                    ""
                };
                let at = if line == 0 {
                    String::new()
                } else {
                    format!(":{line}")
                };
                return Err(format!(
                    "{file}{at}: {}{choice}",
                    message.replace(['\r', '\n'], " ")
                ));
            }
            return Ok((None, vec![]));
        }
        if output.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn script_setup(args: &[String]) -> String {
    format!(
        "{}(__tablesCall, {});",
        include_str!("script.js"),
        json!(args)
    )
}

fn render(output: Output, result: Json) -> Result<Printed, String> {
    match output {
        Output::Json | Output::List(true) => Ok((Some(result.to_string()), vec![])),
        Output::List(false) => {
            let mut paragraphs = vec![];
            for canvas in result["canvases"].as_array().ok_or(BAD_REPLY)? {
                let tables = canvas["tables"].as_array().ok_or(BAD_REPLY)?;
                let width = tables
                    .iter()
                    .fold(0, |w, t| w.max(text(t, "name").chars().count()));
                let open = mark(canvas["open"] == true, " (open)");
                let google = mark(canvas["google"] == true, " (Google Sheets)");
                let name = text(canvas, "name");
                let mut lines = vec![format!("{name}{open}{google}")];
                for table in tables {
                    let name = text(table, "name");
                    let pivot = mark(!table["pivot_of"].is_null(), " (pivot)");
                    lines.push(format!("  {name:width$}  {}{pivot}", text(table, "size")));
                }
                for chart in canvas["charts"].as_array().into_iter().flatten() {
                    let title = chart.as_str().unwrap_or_default();
                    let title = title.replace(['\r', '\n'], "\\n");
                    lines.push(format!("  Chart: {title}"));
                }
                let objects = canvas["objects"].as_array().into_iter().flatten();
                for image in objects.filter(|object| object["kind"] == "Image") {
                    let title = text(image, "title").replace(['\r', '\n'], "\\n");
                    lines.push(format!("  Image: {title}"));
                }
                paragraphs.push(lines.join("\n"));
            }
            Ok((Some(paragraphs.join("\n\n")), vec![]))
        }
        Output::Edit(json, created) => {
            let text = if json {
                result.to_string()
            } else {
                let name = text(&result, "name");
                let range = text(&result, if created { "size" } else { "range" });
                let mut lines = vec![format!("{name} {range}")];
                lines.extend(entries(&result, "results"));
                lines.join("\n")
            };
            Ok((Some(text), entries(&result, "errors")))
        }
        Output::Cells(format, formulas) => {
            let mut rows: Vec<Vec<String>> =
                serde_json::from_value(result["rows"].clone()).map_err(|_| BAD_REPLY)?;
            if rows.is_empty() && format != Format::Json {
                return Ok((None, vec![]));
            }
            if formulas && let Some(range) = result["range"].as_str().and_then(cell::address) {
                let start = range.rect().min;
                for (r, row) in rows.iter_mut().enumerate() {
                    for (c, text) in row.iter_mut().enumerate() {
                        let at = Pos::new(start.col + c as u32, start.row + r as u32).to_string();
                        if let Some(input) = result["inputs"][at].as_str() {
                            *text = input.into();
                        }
                    }
                }
            }
            let text = match format {
                Format::Csv | Format::Tsv => {
                    delimited::write(rows, if format == Format::Tsv { '\t' } else { ',' })
                }
                Format::Json => json!(rows).to_string(),
                Format::Markdown => {
                    let mut lines = vec![];
                    for (i, row) in rows.iter().enumerate() {
                        let escaped = row.iter().map(|s| markdown(s));
                        lines.push(format!("| {} |", escaped.collect::<Vec<_>>().join(" | ")));
                        if i == 0 {
                            lines.push(format!("| {} |", vec!["---"; row.len()].join(" | ")));
                        }
                    }
                    lines.join("\n")
                }
            };
            Ok((Some(text), vec![]))
        }
    }
}

#[cfg(test)]
pub(super) fn execute(
    args: &[String],
    input: impl FnOnce() -> Input,
    call: impl FnMut(&str, &Json) -> Result<Json, String>,
    out: &mut impl Write,
    err: &mut impl Write,
) -> i32 {
    execute_checked(args, input, call, out, err, || false)
}

pub(super) fn execute_checked(
    args: &[String],
    input: impl FnOnce() -> Input,
    call: impl FnMut(&str, &Json) -> Result<Json, String>,
    out: &mut impl Write,
    err: &mut impl Write,
    interrupted: impl Fn() -> bool,
) -> i32 {
    let result = parse(args, input).and_then(|command| {
        reply(command, call, out, &interrupted)
            .map_err(|e| (if interrupted() { 130 } else { 1 }, e))
    });
    let result = result.map(|(text, messages)| {
        for message in messages {
            writeln!(err, "{message}").ok();
        }
        text
    });
    match result {
        Ok(None) => 0,
        Ok(Some(text)) => match writeln!(out, "{text}").and_then(|()| out.flush()) {
            Ok(()) => 0,
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => 0,
            Err(e) => {
                writeln!(err, "Couldn’t write the result: {e}.").ok();
                1
            }
        },
        Err((code, message)) => {
            if code != 130 {
                writeln!(err, "{message}").ok();
            }
            if code == 2 {
                writeln!(err, "Run “tables --canvas help” for examples.").ok();
            }
            code
        }
    }
}

pub(crate) fn run(args: &[String]) -> i32 {
    #[cfg(target_os = "macos")]
    let guard = (args.first().is_some_and(|s| s == "run")
        && args.get(1).is_some_and(|s| s == "--one-step"))
    .then(interrupt::Guard::new);
    let mut output: Box<dyn Write> = Box::new(io::stdout().lock());
    #[cfg(target_os = "macos")]
    if guard.is_some() {
        output = Box::new(interrupt::Output);
    }
    execute_checked(
        args,
        || {
            if io::stdin().is_terminal() {
                return Ok(None);
            }
            let mut text = String::new();
            io::stdin()
                .lock()
                .take(LARGEST + 1)
                .read_to_string(&mut text)?;
            if text.len() as u64 > LARGEST {
                return Err(io::Error::other("it is larger than 32 MB"));
            }
            Ok(Some(text))
        },
        |tool, args| mcp::forward(&SERVICE, tool, args, Some(CLIENT)),
        &mut output,
        &mut io::stderr().lock(),
        || {
            #[cfg(target_os = "macos")]
            return guard.as_ref().is_some_and(interrupt::Guard::interrupted);
            #[cfg(not(target_os = "macos"))]
            false
        },
    )
}
