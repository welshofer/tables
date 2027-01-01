//! AppleScript as it reaches the app. The phrases here become what the Mac makes of them, with the
//! codes of the dictionary, so a word that isn't in it fails as well.

use super::super::applescript::{self, Failure};
use super::super::xml::{self, Element};
use super::*;
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;
use std::sync::{LazyLock, mpsc};
use std::time::{Duration, Instant};

type Answer = Result<Json, (i32, String)>;

static DICTIONARY: LazyLock<Element> = LazyLock::new(|| {
    let text = include_str!("../../assets/Tables.sdef");
    // The reader is for workbooks, which have no document types.
    let (start, rest) = text.split_once("<!DOCTYPE").unwrap();
    let rest = rest.split_once('>').unwrap().1;
    xml::read(format!("{start}{rest}").as_bytes()).unwrap()
});

fn entries(kind: &'static str) -> impl Iterator<Item = &'static Element> {
    let suites = DICTIONARY.all("suite");
    suites.flat_map(move |suite| suite.all(kind))
}

/// The codes of classes, also by their plurals, of properties, or of the words to choose from.
static CLASSES: LazyLock<HashMap<String, &str>> = LazyLock::new(|| {
    let classes = entries("class").flat_map(|class| {
        let name = class.attr("name").unwrap();
        let plural = class.attr("plural").map(str::to_owned);
        let plural = plural.unwrap_or_else(|| format!("{name}s"));
        [name.to_owned(), plural].map(|name| (name, class.attr("code").unwrap()))
    });
    classes.collect()
});
static PROPERTIES: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
    let properties = entries("class").flat_map(|class| class.all("property"));
    // AppleScript has these for everything.
    let always = [("properties", "pALL"), ("length", "leng")];
    properties.map(named).chain(always).collect()
});
static CHOICES: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
    let choices = entries("enumeration").flat_map(|choices| choices.all("enumerator"));
    choices.map(named).collect()
});

fn named(entry: &Element) -> (&str, &str) {
    (entry.attr("name").unwrap(), entry.attr("code").unwrap())
}

/// A word to choose, such as “currency”.
fn choice(word: &str) -> Json {
    json!({"enum": CHOICES[word]})
}

fn missing() -> Json {
    json!({"type": "msng"})
}

/// A phrase such as “value of cell "B2" of table 1 of canvas 1”. It can end in a test of what comes
/// after “every”, such as “whose value of cell 1 is "Online"”.
fn object(phrase: &str) -> Json {
    match phrase.split_once(" whose ") {
        Some((phrase, test)) => part(phrase, Json::Null, Some(&comparison(test))),
        None => part(phrase, Json::Null, None),
    }
}

fn part(phrase: &str, within: Json, test: Option<&Json>) -> Json {
    if phrase.is_empty() {
        return within;
    }
    let (head, rest) = phrase.split_once(" of ").unwrap_or((phrase, ""));
    let (first, class) = head.split_once(' ').unwrap_or((head, ""));
    let all = first == "every" || CLASSES.contains_key(head) && !PROPERTIES.contains_key(head);
    let from = part(rest, within, test.filter(|_| !all));
    let specifier = |class: &str, form: &str, key: Json, from: &Json| json!({"obj ": {"want": {"type": class}, "form": {"enum": form}, "seld": key, "from": from}});
    let place = |at: Json| specifier(CLASSES[class], "indx", at, &from);
    match first {
        "every" if test.is_some() => {
            return specifier(CLASSES[class], "test", test.unwrap().clone(), &from);
        }
        "every" => return place(json!({"abso": "all "})),
        "middle" => return place(json!({"abso": "midd"})),
        "first" => return place(json!(1)),
        "last" => return place(json!(-1)),
        _ => {}
    }
    if all {
        return specifier(CLASSES[head], "indx", json!({"abso": "all "}), &from);
    }
    let Some(at) = head.find(|c: char| c == '"' || c == '-' || c.is_ascii_digit()) else {
        return specifier("prop", "prop", json!({"type": PROPERTIES[head]}), &from);
    };
    let (class, keys) = head.split_at(at);
    let (class, by_id) = match class.trim().strip_suffix(" id") {
        Some(class) => (CLASSES[class], true),
        None => (CLASSES[class.trim()], false),
    };
    let one = |key: &str, from: &Json| match serde_json::from_str(key).unwrap() {
        key @ Json::String(_) if by_id => specifier(class, "ID  ", key, from),
        key @ Json::String(_) => specifier(class, "name", key, from),
        key => specifier(class, "indx", key, from),
    };
    match keys.split_once(" thru ") {
        Some((a, b)) => {
            let [a, b] = [a, b].map(|end| one(end, &json!({"ccnt": null})));
            specifier(
                class,
                "rang",
                json!({"rang": {"star": a, "stop": b}}),
                &from,
            )
        }
        None => one(keys, &from),
    }
}

fn comparison(test: &str) -> Json {
    if let Some((a, b)) = test.split_once(" and ") {
        return json!({"logi": {"logc": {"enum": "AND "}, "term": [comparison(a), comparison(b)]}});
    }
    let ways = [
        (" is not ", "not"),
        (" is ", "=   "),
        (" > ", ">   "),
        (" < ", "<   "),
        (" contains ", "cont"),
        (" starts with ", "bgwt"),
        (" ends with ", "ends"),
    ];
    let split = ways
        .iter()
        .find_map(|(word, code)| Some((test.split_once(word)?, *code)));
    let ((what, than), code) = split.unwrap();
    let than = match than {
        "missing value" => missing(),
        than => serde_json::from_str(than).unwrap(),
    };
    let what = part(what, json!({"exmn": null}), None);
    match code {
        // As AppleScript sends it.
        "not" => {
            let same = json!({"cmpd": {"relo": {"enum": "=   "}, "obj1": what, "obj2": than}});
            json!({"logi": {"logc": {"enum": "NOT "}, "term": [same]}})
        }
        code => json!({"cmpd": {"relo": {"enum": code}, "obj1": what, "obj2": than}}),
    }
}

/// Names and values of properties, as for “with properties”.
fn properties(list: &[(&str, Json)]) -> Json {
    let fields = list
        .iter()
        .map(|(name, value)| (PROPERTIES[name].to_owned(), value.clone()));
    json!({"reco": fields.collect::<Map<_, _>>()})
}

impl Window {
    /// Sends an event and waits for the answer, as osascript does.
    fn event(&mut self, code: &str, given: Map<String, Json>) -> Answer {
        let (send, reply) = mpsc::channel();
        let event = json!({"event": code, "given": given}).to_string();
        self.rt
            .update(|s, tx| _ = applescript::take(s, &event, send, tx));
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            self.rt.frame(FRAME);
            match reply.try_recv() {
                Ok(answer) => {
                    let failed = |Failure { number, message }| (number, message);
                    return answer.map(Option::unwrap_or_default).map_err(failed);
                }
                Err(why) => assert!(
                    why == mpsc::TryRecvError::Empty && Instant::now() < until,
                    "no answer to {event}"
                ),
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn get(&mut self, phrase: &str) -> Answer {
        self.event(
            "coregetd",
            Map::from_iter([("----".into(), object(phrase))]),
        )
    }

    /// What a phrase comes to, or what is wrong with it.
    fn is(&mut self, phrase: &str, value: Json) {
        assert_eq!(self.get(phrase), Ok(value), "{phrase}");
    }

    fn set(&mut self, phrase: &str, to: Json) -> Answer {
        let given = [("----".into(), object(phrase)), ("data".into(), to)];
        self.event("coresetd", Map::from_iter(given))
    }

    /// A command of the dictionary with its parameters.
    fn tell(&mut self, command: &str, direct: Json, with: &[(&str, Json)]) -> Answer {
        let mut commands = entries("command");
        let command = commands.find(|c| c.attr("name") == Some(command)).unwrap();
        let codes: HashMap<_, _> = command.all("parameter").map(named).collect();
        let with = with
            .iter()
            .map(|(name, value)| (codes[name].to_owned(), value.clone()));
        let given = with.chain([("----".to_owned(), direct)]);
        self.event(command.attr("code").unwrap(), given.collect())
    }

    fn make_table(&mut self, name: &str, data: Json) -> Answer {
        let with = [
            ("new", json!({"type": CLASSES["table"]})),
            ("with data", data),
            ("with properties", properties(&[("name", json!(name))])),
        ];
        self.tell("make", Json::Null, &with)
    }

    /// What agents may do has nothing to do with AppleScript.
    fn agents_off(&mut self) {
        self.rt.frame(FRAME);
        self.choose("agents");
        self.rt.click("agents-off");
        self.press(Key::Escape);
    }

    fn undo_title(&self) -> String {
        self.item("undo").title().to_owned()
    }
}

#[test]
fn applescript_finds_things_by_name_number_place_and_test() {
    let mut w = Window::open();
    let b3 = json!([["Online", 4800], ["Retail", 3200]]);
    for (phrase, value) in [
        ("name of every canvas", json!(["Sales overview"])),
        ("name of current canvas", json!("Sales overview")),
        (
            "name of tables of canvas \"SALES overview\"",
            json!(["Revenue", "Summary"]),
        ),
        ("name of table -1 of canvas 1", json!("Summary")),
        (
            "value of cell \"B2\" of table \"Revenue\" of canvas 1",
            json!(4800),
        ),
        ("value of cell 6 of table 1 of canvas 1", json!(4800)),
        (
            "value of cell 2 of last row of table 1 of canvas 1",
            json!(12000),
        ),
        (
            "value of cell \"a3\" of column \"A\" of table 1 of canvas 1",
            json!("Retail"),
        ),
        (
            "value of every cell of range \"A2:B3\" of table 1 of canvas 1",
            json!(["Online", 4800, "Retail", 3200]),
        ),
        (
            "value of every cell of every row of range \"A2:B3\" of table 1 of canvas 1",
            b3.clone(),
        ),
        (
            "value of cells \"B3\" thru \"A2\" of table 1 of canvas 1",
            json!(["Online", 4800, "Retail", 3200]),
        ),
        (
            "value of cells 2 thru 3 of row 2 of table 1 of canvas 1",
            json!([4800, 1900]),
        ),
        (
            "name of column \"Costs\" of table 1 of canvas 1",
            json!("C"),
        ),
        ("address of column \"d\" of table 1 of canvas 1", json!(4)),
        ("name of middle row of table 1 of canvas 1", json!("3")),
        (
            "name of range \"B:C\" of table 1 of canvas 1",
            json!("B1:C6"),
        ),
        (
            "name of row of cell \"C4\" of table 1 of canvas 1",
            json!("4"),
        ),
        (
            "name of parent of table 2 of canvas 1",
            json!("Sales overview"),
        ),
        (
            "address of every row of table 1 of canvas 1 whose value of cell 2 > 2000",
            json!([2, 3, 4, 6]),
        ),
        (
            "address of every row of table 1 of canvas 1 whose value of cell 1 starts with \"w\"",
            json!([4]),
        ),
        (
            "address of every row of table 1 of canvas 1 whose value of cell 2 < 3000 and value of cell 1 is not \"Events\"",
            json!([4]),
        ),
        (
            "name of every cell of row 6 of table 1 of canvas 1 whose formula is missing value",
            json!(["A6"]),
        ),
        (
            "name of every table of canvas 1 whose name contains \"mm\"",
            json!(["Summary"]),
        ),
        (
            "name of every cell of row 2 of table 1 of canvas 1 whose format is {\"type\": \"fcur\"}",
            json!(["B2", "C2"]),
        ),
    ] {
        w.is(phrase, value);
    }
    // What a script gets can be used again, whatever things are called by then.
    let table = w.get("table \"Revenue\" of canvas 1").unwrap();
    w.set("name of table 1 of canvas 1", json!("Income"))
        .unwrap();
    let name = json!({"obj ": {"want": {"type": "prop"}, "form": {"enum": "prop"}, "seld": {"type": "pnam"}, "from": table}});
    let again = w.event("coregetd", Map::from_iter([("----".into(), name)]));
    assert_eq!(again, Ok(json!("Income")));

    // Without “get”, AppleScript leaves it to the app to look into a list.
    let row = "value of every cell of row 2 of table 1 of canvas 1";
    w.is(&format!("length of {row}"), json!(4));
    let last = json!({"want": {"type": "cobj"}, "form": {"enum": "indx"}, "seld": -1, "from": object(row)});
    let last = Map::from_iter([("----".into(), json!({"obj ": last}))]);
    assert_eq!(w.event("coregetd", last), Ok(json!(2900)));
    let cells = object("every cell of row 2 of table 1 of canvas 1");
    let values = [("each", json!({"type": PROPERTIES["value"]}))];
    assert_eq!(w.tell("count", cells, &values), Ok(json!(4)));

    let rows = [("each", json!({"type": CLASSES["row"]}))];
    assert_eq!(
        w.tell("count", object("table 1 of canvas 1"), &rows),
        Ok(json!(6))
    );
    let some = "every row of table 1 of canvas 1 whose value of cell 2 > 2000";
    assert_eq!(w.tell("count", object(some), &[]), Ok(json!(4)));
    for (what, there) in [
        ("table 2 of canvas 1", true),
        ("table 3 of canvas 1", false),
        ("cell \"Z9\" of table 1 of canvas 1", false),
    ] {
        assert_eq!(
            w.tell("exists", object(what), &[]),
            Ok(json!(there)),
            "{what}"
        );
    }
    for (phrase, number, message) in [
        (
            "table \"Nope\" of canvas 1",
            -1728,
            "“Sales overview” has no table named “Nope”.",
        ),
        (
            "table 3 of canvas 1",
            -1719,
            "“Sales overview” has no table 3. It has 2 tables.",
        ),
        (
            "range \"A1:Z9\" of table 1 of canvas 1",
            -1728,
            "“Income” only has the cells A1:D6.",
        ),
        (
            "value of row 1 of table 1 of canvas 1",
            -1728,
            "That isn’t a property of rows.",
        ),
        (
            "cell \"B2\"",
            -1728,
            "Say which table, as in cell 1 of table 1 of current canvas.",
        ),
    ] {
        assert_eq!(w.get(phrase), Err((number, message.into())), "{phrase}");
    }
}

#[test]
fn applescript_values_keep_their_kind() {
    let mut w = Window::open();
    let cell = "cell \"A2\" of table 1 of canvas 1";
    let (value, shown) = (
        format!("value of {cell}"),
        format!("formatted value of {cell}"),
    );
    // Seconds since 1904: December 28, 2026, at midnight and at 2:34:55 PM.
    let [day, moment] = [3_881_260_800_i64, 3_881_313_295].map(|s| json!({"ldt ": s}));
    for (given, back, text) in [
        (json!(12.5), json!(12.5), json!("12.5")),
        (json!(true), json!(true), json!("TRUE")),
        (json!("Phone"), json!("Phone"), json!("Phone")),
        (json!("=1+2"), json!(3), json!("3")),
        (json!("'007"), json!("007"), json!("007")),
        (day.clone(), day, json!("Dec 28, 2026")),
        (moment.clone(), moment, json!("Dec 28, 2026 2:34 PM")),
        // A length of time is no date.
        (json!("26:05:00"), json!("26:05:00"), json!("26:05:00")),
        (missing(), missing(), missing()),
    ] {
        w.set(&value, given.clone()).unwrap();
        w.is(&value, back);
        w.is(&shown, text);
    }
    assert_eq!(w.input(0, 0, 1), "");
    w.is(
        "formula of cell \"D2\" of table 1 of canvas 1",
        json!("=B2-C2"),
    );
    w.is(&format!("formula of {cell}"), missing());
    let (number, _) = w.set(&value, json!({"reco": {}})).unwrap_err();
    assert_eq!(number, -1700);
}

#[test]
fn applescript_formats_keep_a_currency_or_a_time_that_is_there() {
    let mut w = Window::open();
    w.choose("settings");
    w.rt.click("settings-pound");
    w.rt.click("settings-save");
    let rows = [["€5", "6", "=A1*2"], ["9:30", "Dec 28, 2026", "=A2"]];
    w.make_table("Prices", json!(rows)).unwrap();
    for (row, format, shown) in [
        (1, "currency", ["€5.00", "£6.00", "€10.00"]),
        (2, "date and time", ["9:30", "Dec 28, 2026", "9:30"]),
    ] {
        let row = format!("row {row} of table \"Prices\" of canvas 1");
        w.set(&format!("format of {row}"), choice(format)).unwrap();
        w.is(
            &format!("formatted value of every cell of {row}"),
            json!(shown),
        );
        w.is(&format!("format of {row}"), choice(format));
    }
}

#[test]
fn applescript_leaves_a_cell_empty_that_gets_a_missing_value() {
    let mut w = Window::open();
    w.set("row count of table 1 of canvas 1", json!(7)).unwrap();
    let phone = json!(["Phone", 100, 20, missing()]);
    let row = "value of every cell of row 7 of table 1 of canvas 1";
    w.set(row, phone.clone()).unwrap();
    w.is(row, phone.clone());
    // What a list leaves out goes on like the rows above.
    for (data, profit) in [(json!(["Fax", 9, 5]), "=B3-C3"), (phone, "")] {
        let at = json!({"kobj": object("row 3 of table 1 of canvas 1"), "kpos": {"enum": "befo"}});
        let new = [
            ("new", json!({"type": CLASSES["row"]})),
            ("at", json!({"insl": at})),
            ("with data", data),
        ];
        w.tell("make", Json::Null, &new).unwrap();
        assert_eq!(w.input(0, 3, 2), profit);
    }
}

#[test]
fn applescript_leaves_the_rows_between_two_cells_as_they_are() {
    let mut w = Window::open();
    let rows = json!([["Name"], ["Ann"], ["Bob"], [""], ["Bob"], ["Eve"]]);
    w.make_table("Team", rows).unwrap();
    let team = "table \"Team\" of canvas 1";
    let fill = |cells: &str| format!("background color of cells {cells} of {team}");
    for cells in ["2 thru 3", "5 thru 6"] {
        w.set(&fill(cells), json!([65535, 0, 0])).unwrap();
    }
    let bob = format!("value of every cell of {team} whose value is \"Bob\"");
    w.set(&bob, json!("Rob")).unwrap();
    let names = ["Name", "Ann", "Rob", "", "Rob", "Eve"];
    assert_eq!([0, 1, 2, 3, 4, 5].map(|row| w.input(2, 0, row)), names);
    w.is(&fill("4 thru 4"), json!([missing()]));
}

#[test]
fn applescript_clears_and_formats_only_the_cells_that_show() {
    let mut w = Window::open();
    w.menu("table-0-row-2", "hide-rows");
    let cells = "range \"A2:C4\" of table 1 of canvas 1";
    let row = |w: &Window| {
        let sheet = &w.rt.state.project().tables[0].sheet;
        [0, 1, 2, 3].map(|col| sheet.cell(Pos::new(col, 2)).cloned())
    };
    let hidden = row(&w);
    w.set(&format!("format of {cells}"), choice("percent"))
        .unwrap();
    w.set(
        &format!("background color of {cells}"),
        json!([65535, 0, 0]),
    )
    .unwrap();
    assert_eq!(row(&w), hidden);
    w.is(
        "format of cell \"B4\" of table 1 of canvas 1",
        choice("percent"),
    );
    w.tell("clear", object(cells), &[]).unwrap();
    assert_eq!(row(&w), hidden);
    let [none, retail] = [missing(), json!("Retail")];
    w.is(
        &format!("value of every cell of column 1 of {cells}"),
        json!([none, retail, none]),
    );
    w.shortcut('z');
    w.is(
        &format!("value of every cell of column 1 of {cells}"),
        json!(["Online", "Retail", "Wholesale"]),
    );
}

#[test]
fn applescript_asks_which_column_a_name_means_if_it_can_be_two() {
    let mut w = Window::open();
    let rows = json!([["Name", "A", "B", "C"], ["Ann", 1, 2, 3]]);
    w.make_table("Grades", rows).unwrap();
    let grades = "table \"Grades\" of canvas 1";
    let why = "“A” is the letter of one column of “Grades” and the heading of another one. Use the number, column 1 or column 2.";
    let column = object(&format!("column \"A\" of {grades}"));
    assert_eq!(w.tell("delete", column, &[]), Err((-1728, why.to_owned())));
    for (name, address) in [("name", 1), ("D", 4), ("B:B", 2)] {
        w.is(
            &format!("address of column \"{name}\" of {grades}"),
            json!(address),
        );
    }
    // What the app calls a column stays that one, whatever the headings are.
    let second = w.get(&format!("column of cell \"B1\" of {grades}"));
    w.tell("delete", second.unwrap(), &[]).unwrap();
    w.is(
        &format!("value of every cell of row 1 of {grades}"),
        json!(["Name", "B", "C"]),
    );
}

#[test]
fn applescript_sets_properties_in_the_order_that_they_need() {
    let mut w = Window::open();
    let table = "table 1 of canvas 1";
    let given = [
        ("name", json!("Sales")),
        ("row count", json!(4)),
        ("footer row count", json!(1)),
    ];
    w.set(&format!("properties of {table}"), properties(&given))
        .unwrap();
    w.is(
        &format!("value of every cell of column 1 of {table}"),
        json!(["Channel", "Online", "Retail", "Total"]),
    );
    // A footer goes below a single row first.
    w.make_table("One", json!([["Tea"]])).unwrap();
    let one = "table \"One\" of canvas 1";
    let given = [given[1].clone(), given[2].clone()];
    w.set(&format!("properties of {one}"), properties(&given))
        .unwrap();
    w.is(&format!("row count of {one}"), json!(4));
    w.is(&format!("footer row count of {one}"), json!(1));

    let sums = [
        ("new", json!({"type": CLASSES["table"]})),
        (
            "with data",
            json!([["Item", "Price"], ["Tea", 4], ["Total", "=SUM(B2:B2)"]]),
        ),
        (
            "with properties",
            properties(&[
                ("row count", json!(5)),
                ("name", json!("Sums")),
                ("footer row count", json!(1)),
            ]),
        ),
    ];
    w.tell("make", Json::Null, &sums).unwrap();
    assert_eq!(
        [1, 2, 3, 4].map(|row| w.input(3, 1, row)),
        ["4", "", "", "=SUM(B2:B4)"]
    );

    // The value is typed into a cell that has the format already, whatever was in it.
    let cell = format!("cell \"B2\" of {table}");
    for (value, format, result) in [
        (json!("007"), "text", json!("007")),
        (json!(5), "automatic", json!(5)),
        (json!("12"), "percent", json!(0.12)),
    ] {
        let given = properties(&[("value", value), ("format", choice(format))]);
        w.set(&format!("properties of {cell}"), given).unwrap();
        w.is(&format!("value of {cell}"), result);
        w.is(&format!("format of {cell}"), choice(format));
    }
    let new = [
        ("new", json!({"type": CLASSES["column"]})),
        ("at", object(table)),
        ("with data", json!(["Code", "007"])),
        ("with properties", properties(&[("format", choice("text"))])),
    ];
    w.tell("make", Json::Null, &new).unwrap();
    w.is(&format!("value of cell \"E2\" of {table}"), json!("007"));
}

#[test]
fn applescript_calculates_once_for_many_rows_or_cells() {
    let some = |what: &str, value: &str| {
        format!("every {what} of table 1 of canvas 1 whose {value} ends with \"e\"")
    };
    let (rows, cells) = (some("row", "value of cell 1"), some("cell", "value"));
    for command in ["delete", "clear", "set"] {
        let mut w = Window::open();
        w.rt.click("table-0-B5");
        let before = w.rt.state.project().results.runs;
        match command {
            "set" => {
                let same = properties(&[("value", json!("Same")), ("text wrap", json!(true))]);
                w.set(&format!("properties of {cells}"), same)
            }
            "clear" => w.tell(command, object(&cells), &[]),
            _ => w.tell(command, object(&rows), &[]),
        }
        .unwrap();
        let project = w.rt.state.project();
        // Values and looks change one after the other.
        let times = if command == "set" { 2 } else { 1 };
        assert_eq!(project.results.runs - before, times, "{command}");
        if command == "delete" {
            assert_eq!(project.active, (0, Pos::new(1, 2)));
            w.is(
                "value of every cell of column 2 of table 1 of canvas 1",
                json!(["Sales", 3200, 1600, 4800]),
            );
        }
    }
}

#[test]
fn applescript_changes_are_one_step_all_or_nothing_and_listed_once() {
    let mut w = Window::open();
    w.agents_off();
    let both = "value of every cell of row 2 of every table of canvas 1";
    let before = w.get(both).unwrap();
    w.set(both, json!(7)).unwrap();
    w.is(both, json!([[7, 7, 7, 7], [7, 7, 7, 7]]));
    assert_eq!(w.undo_title(), "Undo Changes by AppleScript");
    w.shortcut('z');
    w.is(both, before.clone());
    assert!(!w.item("undo").is_enabled());
    w.run("redo");
    w.is(both, json!([[7, 7, 7, 7], [7, 7, 7, 7]]));
    w.shortcut('z');

    // Lists give each cell its own value, also row by row.
    let some = "value of every cell of range \"B2:C3\" of table 1 of canvas 1";
    w.set(some, json!([1, 2, 3, 4])).unwrap();
    w.is(some, json!([1, 2, 3, 4]));
    w.set(some, json!([[5, 6], [7, 8]])).unwrap();
    w.is(some, json!([5, 6, 7, 8]));
    for (values, why) in [
        (
            json!([1, 2, 3]),
            "There are 3 values for 4 cells. Give one for each.",
        ),
        (
            json!([[1], [2], [3], [4]]),
            "Give one list for each row, with a value for each of its cells.",
        ),
    ] {
        assert_eq!(w.set(some, values), Err((-10000, why.into())));
    }
    // A loop over cells doesn’t push everything else out of the list of changes.
    let changes = &w.rt.state.agents.changes;
    let about = changes
        .iter()
        .map(|c| (c.client.as_str(), c.table.is_some()));
    assert_eq!(
        about.collect::<Vec<_>>(),
        [("AppleScript", true), ("AppleScript", false)]
    );

    // The second table refuses, so the first one stays as it is, too.
    w.shortcut('z');
    w.shortcut('z');
    w.set("locked of table 2 of canvas 1", json!(true)).unwrap();
    let locked = (-10006, locks::LOCKED.to_owned());
    for (what, to) in [
        (both, json!(1)),
        ("name of tables of canvas 1", json!("Same")),
    ] {
        assert_eq!(w.set(what, to), Err(locked.clone()), "{what}");
    }
    w.is(both, before);
    w.is("name of tables of canvas 1", json!(["Revenue", "Summary"]));
    // A record can unlock a table and change it, or change it and lock it.
    for (locked, name) in [(false, "Sums"), (true, "Kept")] {
        let given = properties(&[("name", json!(name)), ("locked", json!(locked))]);
        w.set("properties of table 2 of canvas 1", given).unwrap();
        w.is("name of table 2 of canvas 1", json!(name));
        w.is("locked of table 2 of canvas 1", json!(locked));
    }
    for name in ["Sums", "Summary", "Summary"] {
        w.shortcut('z');
        w.is("name of table 2 of canvas 1", json!(name));
    }
    w.is("locked of table 2 of canvas 1", json!(false));
}

#[test]
fn applescript_cannot_target_the_previous_canvas_during_excel_open() {
    let mut w = Window::open();
    let gate = w.rt.state.excel.pause();
    let file = "tests/fixtures/open-1900.xlsx".into();
    w.rt.update(|s, tx| s.open_documents(&[file], tx));
    let cell = "value of cell \"B2\" of table 1 of current canvas";
    assert_eq!(w.set(cell, json!(0)).unwrap_err().0, -47);
    assert_eq!(w.get(cell).unwrap_err().0, -47);
    gate.send(()).unwrap();
    w.wait_excel();
    w.is("name of current canvas", json!("open-1900"));
    w.is("value of cell \"B2\" of table 1 of canvas 1", json!(4800));
}

#[test]
fn applescript_waits_for_someone_who_is_in_the_middle_of_something() {
    let mut w = Window::open();
    let (sales, other) = (
        "value of cell \"B2\" of table 1 of canvas 1",
        "name of canvas 1",
    );
    w.rt.click("table-0-B3");
    w.keys("12");
    for (what, to) in [(sales, json!(1)), (other, json!("Plan"))] {
        let (number, why) = w.set(what, to).unwrap_err();
        assert_eq!(number, -47, "{what}");
        assert_eq!(
            why,
            "Someone is typing in B3 of “Revenue”. Try again in a moment, or press Return or Escape there."
        );
    }
    w.is(sales, json!(4800));
    assert_eq!(w.rt.state.input.text, "12");
    w.press(Key::Escape);
    let (x, y) = w.at("table-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 30.0, y + 30.0);
    w.rt.frame(FRAME);
    assert_eq!(w.set(sales, json!(1)).unwrap_err().0, -47);
    w.rt.pointer_up(x + 30.0, y + 30.0);
    w.rt.frame(FRAME);
    w.set(sales, json!(1)).unwrap();
    w.is(sales, json!(1));

    w.rt.click("table-0-B2");
    w.run("add-pivot");
    let (number, why) = w
        .set("value of cell 1 of last table of canvas 1", json!(1))
        .unwrap_err();
    assert_eq!(number, -10006);
    assert!(
        why.contains("is a pivot table. Its cells follow the table that it sums up"),
        "{why}"
    );
}

#[test]
fn applescript_makes_and_deletes_tables_rows_columns_and_canvases() {
    let mut w = Window::open();
    let table = |name: &str| {
        (
            json!({"type": CLASSES["table"]}),
            format!("table \"{name}\" of canvas 1"),
        )
    };
    let (class, prices) = table("Prices");
    let given = [
        ("new", class.clone()),
        ("at", object("canvas 1")),
        (
            "with data",
            json!([
                ["Item", "Price"],
                ["Tea", 4],
                ["Coffee", 6],
                ["Total", "=SUM(B2:B3)"]
            ]),
        ),
        (
            "with properties",
            properties(&[
                ("name", json!("Prices")),
                ("footer row count", json!(1)),
                ("locked", json!(false)),
            ]),
        ),
    ];
    let made = w.tell("make", Json::Null, &given).unwrap();
    assert_eq!(made, w.get(&prices).unwrap());
    assert_eq!(w.undo_title(), "Undo Changes by AppleScript");

    // Rows come and go above the footer, which sums them up.
    let new_row = [
        ("new", json!({"type": CLASSES["row"]})),
        (
            "at",
            json!({"insl": {"kobj": object(&prices), "kpos": {"enum": "end "}}}),
        ),
        ("with data", json!(["Cocoa", 5])),
    ];
    w.tell("make", Json::Null, &new_row).unwrap();
    w.is(
        &format!("value of every cell of column 2 of {prices}"),
        json!(["Price", 4, 6, 5, 15]),
    );
    w.set(&format!("row count of {prices}"), json!(7)).unwrap();
    w.is(
        &format!("value of every cell of column 1 of {prices}"),
        json!([
            "Item",
            "Tea",
            "Coffee",
            "Cocoa",
            missing(),
            missing(),
            "Total"
        ]),
    );
    w.set(&format!("row count of {prices}"), json!(4)).unwrap();
    w.is(
        &format!("value of every cell of column 2 of {prices}"),
        json!(["Price", 4, 6, 10]),
    );
    let dear = object(&format!("every row of {prices} whose value of cell 2 is 6"));
    w.tell("delete", dear, &[]).unwrap();
    w.is(
        &format!("value of every cell of column 2 of {prices}"),
        json!(["Price", 4, 4]),
    );
    let column = w.tell(
        "add column before",
        object(&format!("cell \"B2\" of {prices}")),
        &[],
    );
    assert_eq!(column, w.get(&format!("column 2 of {prices}")));
    w.is(&format!("column count of {prices}"), json!(3));
    w.tell(
        "remove",
        object(&format!("columns 2 thru 2 of {prices}")),
        &[],
    )
    .unwrap();
    let (_, why) = w
        .tell("delete", object(&format!("every column of {prices}")), &[])
        .unwrap_err();
    assert_eq!(why, "A table needs at least one row and one column.");

    // Tables without a name or a place go to the open canvas.
    w.tell("make", Json::Null, &[("new", class)]).unwrap();
    w.is(
        "name of tables of canvas 1",
        json!(["Revenue", "Summary", "Prices", "Table1"]),
    );
    w.tell("delete", object("tables 1 thru 3 of canvas 1"), &[])
        .unwrap();
    w.is("name of tables of canvas 1", json!(["Table1"]));
    w.shortcut('z');
    w.is(
        "name of tables of canvas 1",
        json!(["Revenue", "Summary", "Prices", "Table1"]),
    );

    let canvas = [
        ("new", json!({"type": CLASSES["canvas"]})),
        ("with properties", properties(&[("name", json!("Plan"))])),
    ];
    w.tell("make", Json::Null, &canvas).unwrap();
    w.is("name of current canvas", json!("Plan"));
    w.set("current canvas", object("canvas \"Sales overview\""))
        .unwrap();
    w.is("name of current canvas", json!("Sales overview"));
    w.tell("delete", object("canvas \"Plan\""), &[]).unwrap();
    w.is("name of every canvas", json!(["Sales overview"]));
    assert_eq!(w.rt.state.deleted.len(), 1);
}

#[test]
fn applescript_sets_how_cells_look_and_sorts_clears_and_selects() {
    let mut w = Window::open();
    let cells = "range \"B2:C3\" of table 1 of canvas 1";
    let before = w.rt.state.project().tables[0].sheet.style(B2);
    let red = json!([59367, 0, 2827]);
    for (what, to, back) in [
        ("format", choice("percent"), choice("percent")),
        ("format", choice("scientific"), choice("scientific")),
        ("format", choice("fraction"), choice("fraction")),
        ("format", choice("automatic"), choice("automatic")),
        ("alignment", choice("center"), choice("center")),
        ("vertical alignment", choice("top"), choice("top")),
        ("text wrap", json!(true), json!(true)),
        ("font size", json!(18), json!(18)),
        // The nearest color that the app has.
        ("background color", json!([65535, 0, 0]), red),
        ("text color", missing(), missing()),
    ] {
        w.set(&format!("{what} of {cells}"), to).unwrap();
        w.is(&format!("{what} of {cells}"), back.clone());
        w.is(
            &format!("{what} of cell \"C3\" of table 1 of canvas 1"),
            back,
        );
    }
    w.is(
        "background color of row 2 of table 1 of canvas 1",
        missing(),
    );
    w.set("width of every column of table 1 of canvas 1", json!(150))
        .unwrap();
    w.is(
        "width of every column of table 1 of canvas 1",
        json!([150.0, 150.0, 150.0, 150.0]),
    );
    w.shortcut('z');
    w.set("height of row 2 of table 1 of canvas 1", json!(50))
        .unwrap();
    w.is("height of row 2 of table 1 of canvas 1", json!(50.0));
    let (number, _) = w
        .set(&format!("format of {cells}"), choice("checkbox"))
        .unwrap_err();
    assert_eq!(number, -10006);
    w.tell("clear", object(cells), &[]).unwrap();
    w.is(
        &format!("value of every cell of {cells}"),
        json!([missing(), missing(), missing(), missing()]),
    );
    assert_eq!(
        w.rt.state.project().tables[0].sheet.style(B2),
        Style::default()
    );
    while w.item("undo").is_enabled() {
        w.shortcut('z');
    }
    assert_eq!(w.rt.state.project().tables[0].sheet.style(B2), before);

    let by = [
        ("by", object("column \"Sales\" of current canvas")),
        ("direction", choice("ascending")),
    ];
    w.tell("sort", object("table 1 of canvas 1"), &by).unwrap();
    w.is(
        "value of every cell of column 1 of table 1 of canvas 1",
        json!([
            "Channel",
            "Events",
            "Wholesale",
            "Retail",
            "Online",
            "Total"
        ]),
    );

    let selection = "selection range of table 1 of canvas 1";
    w.is(selection, missing());
    w.set(selection, object(cells)).unwrap();
    assert_eq!(w.rt.state.project().range().to_string(), "B2:C3");
    w.is(
        "name of selection range of table 1 of canvas 1",
        json!("B2:C3"),
    );
    assert_eq!(w.undo_title(), "Undo Changes by AppleScript");
}

#[test]
fn applescript_runs_javascript_and_saved_scripts_and_gets_their_results() {
    let mut w = Window::open();
    w.saved_script("canvas.table('Revenue').cell('B2').value = 7; print('Done,', args[0])");
    w.agents_off();
    let run = |w: &mut Window, source: &str| {
        w.tell(
            "do JavaScript",
            json!(source),
            &[("with arguments", json!(["a", 2]))],
        )
    };
    for (source, result) in [
        ("return canvas.tables.length", json!(2)),
        (
            "canvas.tables.map(t => t.name)",
            json!(["Revenue", "Summary"]),
        ),
        ("return args", json!(["a", "2"])),
        ("print(1); print(2)", json!("1\n2")),
        (
            "return {total: 3, none: null}",
            json!({"reco": {"usrf": ["total", 3, "none", missing()]}}),
        ),
        ("let x = 1", Json::Null),
        (
            "tool('edit', {calls: [{tool: 'add_rows', arguments: {table: 'Summary', rows: [['Sum']]}}]}).results.length",
            json!(1),
        ),
    ] {
        assert_eq!(run(&mut w, source), Ok(result), "{source}");
    }
    let sales = "value of cell \"B2\" of table 1 of canvas 1";
    let set = "const t = canvas.table('Revenue');\nfor (let i = 2; i < 4; i++) t.cell('B' + i).value = i;\n";
    let failed = (
        -10000,
        "The script stopped in line 3: No more. Its changes were undone.".into(),
    );
    assert_eq!(
        run(&mut w, &format!("{set}throw new Error('No more')")),
        Err(failed)
    );
    w.is(sales, json!(4800));
    run(&mut w, set).unwrap();
    w.is(
        "value of cells \"B2\" thru \"B3\" of table 1 of canvas 1",
        json!([2, 3]),
    );
    assert_eq!(w.undo_title(), "Undo Script “AppleScript”");
    w.shortcut('z');
    w.is(sales, json!(4800));

    let name = w.get("name of first saved script").unwrap();
    let with = [("with arguments", json!("Ann"))];
    assert_eq!(
        w.tell("run saved script", name, &with),
        Ok(json!("Done, Ann"))
    );
    w.is(sales, json!(7));
    let missing = w.tell("run saved script", json!("Nope"), &[]).unwrap_err();
    assert_eq!(
        missing,
        (
            -1728,
            "Tables Canvas has no saved script named “Nope”.".into()
        )
    );

    // Someone can stop it, and then nothing stays of what it did.
    let (send, reply) = mpsc::channel();
    let source = format!("{set}while (true) {{}}");
    let event = json!({"event": "TbCvDoJS", "given": {"----": source}}).to_string();
    w.rt.update(|s, tx| _ = applescript::take(s, &event, send, tx));
    let until = Instant::now() + Duration::from_secs(15);
    while w.get(sales) != Ok(json!(2)) {
        assert!(Instant::now() < until);
    }
    assert_eq!(w.set(sales, json!(1)).unwrap_err().0, -47);
    w.press(Key::Escape);
    let stopped = loop {
        assert!(Instant::now() < until);
        w.rt.frame(FRAME);
        if let Ok(answer) = reply.try_recv() {
            break answer.unwrap_err();
        }
    };
    assert_eq!(stopped.number, -128);
    w.is(sales, json!(7));
}

#[test]
fn applescript_files_that_come_during_a_script_open_when_it_is_done() {
    let folder = persistence_tests::Workspace::new();
    let mut w = Window::open();
    let file = |name: &str| folder.path().with_file_name(name);
    let (plan, fruit) = (file("Plan.tablescanvas"), file("Fruit.csv"));
    let own = [
        ("to", json!({"file": plan})),
        ("as", choice("Tables Canvas")),
    ];
    w.tell("export", object("canvas 1"), &own).unwrap();
    std::fs::write(&fruit, "Item,Price\nTea,4\n").unwrap();

    let (send, reply) = mpsc::channel();
    let source = "const cell = canvas.table('Revenue').cell('B2');\nfor (let i = 0; i < 40; i++) cell.value = i;\nthrow new Error('No more')";
    let event = json!({"event": "TbCvDoJS", "given": {"----": source}}).to_string();
    w.rt.update(|s, tx| _ = applescript::take(s, &event, send, tx));
    let until = Instant::now() + Duration::from_secs(15);
    let sales = "value of cell \"B2\" of table 1 of canvas 1";
    while w.get(sales) == Ok(json!(4800)) {
        assert!(Instant::now() < until);
    }
    w.rt.update(|s, tx| {
        s.open_documents(&[plan], tx);
        s.open_documents(&[fruit], tx);
    });
    w.is("name of every canvas", json!(["Sales overview"]));
    let failed = loop {
        assert!(Instant::now() < until);
        w.rt.frame(FRAME);
        if let Ok(answer) = reply.try_recv() {
            break answer.unwrap_err();
        }
    };
    assert_eq!(
        failed.message,
        "The script stopped in line 3: No more. Its changes were undone."
    );
    w.is(sales, json!(4800));
    w.is("name of every canvas", json!(["Sales overview", "Plan"]));
    w.is(
        "name of every table of current canvas",
        json!(["Revenue", "Summary", "Fruit"]),
    );
}

#[test]
fn applescript_exports_the_same_files_as_the_share_menu() {
    let folder = persistence_tests::Workspace::new();
    let mut w = Window::open();
    let to = |name: &str| ("to", json!({"file": folder.path().with_file_name(name)}));
    let read = |name: &str| std::fs::read(folder.path().with_file_name(name));
    for (what, name, kind, start) in [
        (
            "table 1 of canvas 1",
            "a.csv",
            "CSV",
            "Channel,Sales,Costs,Profit\nOnline,\"$4,800.00\"",
        ),
        ("canvas 1", "a.xlsx", "Excel", "PK"),
        ("canvas 1", "a.pdf", "PDF", "%PDF"),
    ] {
        let with = [to(name), ("as", choice(kind))];
        assert_eq!(
            w.tell("export", object(what), &with),
            Ok(Json::Null),
            "{name}"
        );
        let bytes = read(name).unwrap();
        assert!(
            bytes.starts_with(start.as_bytes()),
            "{name}: {:?}",
            &bytes[..40]
        );
    }
    let own = [to("a.tablescanvas"), ("as", choice("Tables Canvas"))];
    w.tell("export", object("canvas 1"), &own).unwrap();
    let copy = persistence::document::read(&read("a.tablescanvas").unwrap()).unwrap();
    assert_eq!(copy.tables[1].sheet.input(B2), TOTAL);
    for (what, name, kind, number) in [
        ("canvas 1", "none/a.pdf", "PDF", -43),
        ("canvas 1", "b.csv", "CSV", -10000),
        ("table 1 of canvas 1", "b.xlsx", "Excel", -10000),
    ] {
        let with = [to(name), ("as", choice(kind))];
        assert_eq!(
            w.tell("export", object(what), &with).unwrap_err().0,
            number,
            "{name}"
        );
        assert!(read(name).is_err());
    }
}

#[test]
fn applescript_knows_every_word_of_its_dictionary() {
    let mut w = Window::open();
    w.saved_script("print(1)");
    w.set(
        "selection range of table 1 of canvas 1",
        object("range \"A1:B2\" of table 1 of canvas 1"),
    )
    .unwrap();
    let things = HashMap::from([
        ("application", ""),
        ("canvas", "canvas 1"),
        ("table", "table 1 of canvas 1"),
        ("range", "range \"B2:C3\" of table 1 of canvas 1"),
        ("cell", "cell \"B2\" of table 1 of canvas 1"),
        ("row", "row 2 of table 1 of canvas 1"),
        ("column", "column 2 of table 1 of canvas 1"),
        ("saved script", "saved script 1"),
    ]);
    let property = |word: &str, of: &str| match of {
        "" => word.to_owned(),
        of => format!("{word} of {of}"),
    };
    for class in entries("class") {
        let (name, code) = named(class);
        let parent = entries("class").find(|c| c.attr("name") == class.attr("inherits"));
        let of = things[name];
        let all = w.get(&property("properties", of)).unwrap();
        let mut all = all["reco"].as_object().unwrap().clone();
        assert_eq!(all.remove("pcls"), Some(json!({"type": code})));
        for word in class
            .all("property")
            .chain(parent.into_iter().flat_map(|p| p.all("property")))
        {
            let (name, code) = named(word);
            let phrase = property(name, of);
            let value = w.get(&phrase).unwrap();
            all.remove(code);
            // What can be set takes back what it has, if all cells have the same.
            let again = w.set(&phrase, value.clone());
            match word.attr("access") {
                Some("r") => assert_eq!(again.unwrap_err().0, -10006, "{phrase}"),
                _ if value == missing() => {}
                _ => assert_eq!(again, Ok(Json::Null), "{phrase} to {value}"),
            }
        }
        assert!(all.is_empty(), "{name} has more: {all:?}");
        for element in class.all("element") {
            let element = CLASSES[element.attr("type").unwrap()];
            let each = [("each", json!({"type": element}))];
            let count = w.tell("count", object(of), &each);
            assert!(
                count.is_ok() || element == CLASSES["range"],
                "{name} {element}"
            );
        }
    }
    let mut known: Vec<_> = entries("command").map(|c| named(c).1).collect();
    let mut taken = applescript::EVENTS[3..].to_vec();
    known.sort_unstable();
    taken.sort_unstable();
    assert_eq!(known, taken);
}

#[test]
fn applescript_finds_a_row_in_its_place_until_it_is_quiet() {
    let mut w = Window::open();
    let rows = json!([
        ["Channel", "Amount"],
        ["Events", 1],
        ["Retail", 2],
        ["Online", 3]
    ]);
    w.make_table("Orders", rows).unwrap();
    w.go(2, 0, 1);
    w.choose("add-category");
    let orders = "table \"Orders\" of canvas 1";
    let column = |w: &Window, col: u32| {
        let rows = 1..w.rt.state.project().tables[2].rows;
        let inputs = rows.map(|row| w.input(2, col, row));
        inputs.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(column(&w, 0), "Events Online Retail");
    let end = json!({"kobj": object(&format!("rows of {orders}")), "kpos": {"enum": "end "}});
    let new = [
        ("new", json!({"type": CLASSES["row"]})),
        ("at", json!({"insl": end})),
    ];
    w.tell("make", Json::Null, &new).unwrap();
    for (n, value) in [(1, json!("Events")), (2, json!(50))] {
        w.set(&format!("value of cell {n} of row -1 of {orders}"), value)
            .unwrap();
    }
    assert_eq!(column(&w, 0), "Events Online Retail Events");
    assert_eq!(column(&w, 1), "1 3 2 50");
    w.rt.frame(1.0);
    assert_eq!(column(&w, 1), "1 3 2 50");
    w.rt.frame(1.5);
    assert_eq!(column(&w, 1), "1 50 3 2");
    assert_eq!(w.undo_title(), "Undo Group Rows");
    w.shortcut('z');
    assert_eq!(column(&w, 1), "1 3 2 50");
    // An agent doesn't have to wait.
    w.set(
        &format!("value of cell 1 of row 2 of {orders}"),
        json!("Zoo"),
    )
    .unwrap();
    let read = w.agent("read_table", json!({"table": "Orders"})).unwrap();
    assert_eq!(read["rows"][5 - 1][0], "Zoo");
}
