//! Cells that stand out by themselves: rules that color cells whose value passes a test.

use super::{Canvas, Table, charts};
use crate::engine::functions::contains;
use crate::engine::value::parse_literal;
use crate::engine::{Pos, Rect, Splice, Style, Tint, Value};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{
    Align, Cursor, El, Key, KeyEvent, PopupItem, PopupMenu, TextEdit, Tx, col, el, icon, row, text,
    text_input,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Test {
    #[default]
    More,
    AtLeast,
    Less,
    AtMost,
    Is,
    IsNot,
    Between,
    Outside,
    Contains,
    Lacks,
    Starts,
    Ends,
    Empty,
    Filled,
}

impl Test {
    /// With the words the inspector uses, in its order. A line goes before the text tests.
    const ALL: [(Self, &'static str); 14] = [
        (Self::More, "Greater than"),
        (Self::AtLeast, "At least"),
        (Self::Less, "Less than"),
        (Self::AtMost, "At most"),
        (Self::Between, "Between"),
        (Self::Outside, "Not between"),
        (Self::Is, "Equal to"),
        (Self::IsNot, "Not equal to"),
        (Self::Contains, "Contains"),
        (Self::Lacks, "Doesn’t contain"),
        (Self::Starts, "Starts with"),
        (Self::Ends, "Ends with"),
        (Self::Empty, "Is empty"),
        (Self::Filled, "Isn’t empty"),
    ];

    fn title(self) -> &'static str {
        let known = Self::ALL.iter().find(|(test, _)| *test == self);
        known.map_or("", |(_, title)| title)
    }

    /// How many values it compares with.
    pub(super) fn values(self) -> usize {
        match self {
            Self::Empty | Self::Filled => 0,
            Self::Between | Self::Outside => 2,
            _ => 1,
        }
    }

    fn numeric(self) -> bool {
        use Test::{AtLeast, AtMost, Between, Less, More, Outside};
        matches!(self, More | AtLeast | Less | AtMost | Between | Outside)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Rule {
    /// First and last column, then first and last row.
    pub(super) area: [u32; 4],
    pub(super) test: Test,
    /// As typed: `100`, `$5`, `2026-03-01` or text.
    #[serde(default)]
    pub(super) values: Vec<String>,
    #[serde(default)]
    pub(super) fill: Option<Tint>,
    #[serde(default)]
    pub(super) color: Option<Tint>,
    #[serde(default)]
    pub(super) bold: bool,
}

fn number(typed: &str) -> Option<f64> {
    match parse_literal(typed).0 {
        Value::Num(n) => Some(n),
        _ => None,
    }
}

/// Whether a cell passes a test against these values, given as someone typed them.
pub(super) fn passes(test: Test, values: &[String], value: &Value, shown: &str) -> bool {
    let n = match value {
        Value::Num(n) => Some(*n),
        _ => None,
    };
    let typed = |i: usize| values.get(i).map_or("", String::as_str);
    let compare = |f: fn(&f64, &f64) -> bool| {
        n.zip(number(typed(0)))
            .is_some_and(|(n, than)| f(&n, &than))
    };
    let (text, part) = (shown.to_lowercase(), typed(0).to_lowercase());
    // Equal to 5 is about numbers, equal to '5 or to Rent about text.
    let is = match number(typed(0)) {
        Some(than) => n.map(|n| Value::Num(n).compare(&Value::Num(than)).is_eq()),
        None => {
            let than = part.strip_prefix('\'').unwrap_or(&part);
            (!text.is_empty()).then(|| text == than)
        }
    };
    let between = number(typed(0)).zip(number(typed(1))).zip(n);
    let between = between.map(|((a, b), n)| (a.min(b)..=a.max(b)).contains(&n));
    match test {
        Test::More => compare(f64::gt),
        Test::AtLeast => compare(f64::ge),
        Test::Less => compare(f64::lt),
        Test::AtMost => compare(f64::le),
        Test::Is => is == Some(true),
        Test::IsNot => is == Some(false),
        Test::Between => between == Some(true),
        Test::Outside => between == Some(false),
        Test::Contains => !part.is_empty() && contains(&text, &part),
        Test::Lacks => !part.is_empty() && !contains(&text, &part),
        Test::Starts => !part.is_empty() && text.starts_with(&part),
        Test::Ends => !part.is_empty() && text.ends_with(&part),
        Test::Empty => text.is_empty(),
        Test::Filled => !text.is_empty(),
    }
}

impl Rule {
    fn rect(&self) -> Rect {
        let [left, right, top, bottom] = self.area;
        Rect::new(Pos::new(left, top), Pos::new(right, bottom))
    }

    fn passes(&self, value: &Value, shown: &str) -> bool {
        passes(self.test, &self.values, value, shown)
    }

    fn describe(&self) -> String {
        format!("{} {}", self.test.title(), self.values.join(" and "))
    }
}

impl Table {
    /// Gives a cell the looks of the first rule it passes.
    pub(super) fn highlight(&self, at: Pos, value: &Value, shown: &str, style: &mut Style) {
        let mut rules = self.rules.iter().filter(|rule| rule.rect().contains(at));
        if let Some(rule) = rules.find(|rule| rule.passes(value, shown)) {
            style.fill = rule.fill.or(style.fill);
            style.color = rule.color.or(style.color);
            style.bold |= rule.bold;
        }
    }

    pub(super) fn splice_rules(&mut self, edit: Splice) {
        self.rules.retain_mut(|rule| {
            let moved = charts::moved(rule.rect(), edit);
            if let Some(Rect { min, max }) = moved {
                rule.area = [min.col, max.col, min.row, max.row];
            }
            moved.is_some()
        });
    }
}

/// A rule being made.
pub(super) struct Draft {
    test: Test,
    values: [TextEdit; 2],
    tint: Tint,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            test: Test::default(),
            values: ["", ""].map(TextEdit::new),
            tint: Tint::Red,
        }
    }
}

impl Canvas {
    pub(super) fn show_rules(&mut self, tx: &mut Tx) {
        self.inspector = true;
        // The rules are the last thing in a long inspector.
        tx.scroll_into_view("rule-add");
        tx.focus("rule-value-0", false);
        tx.instant();
    }

    fn add_rule(&mut self, tx: &mut Tx) {
        let Draft { test, values, tint } = &self.draft;
        let values = values.iter().take(test.values());
        let values: Vec<_> = values.map(|v| v.text.trim().to_owned()).collect();
        if values.iter().any(String::is_empty) {
            self.notice = Some("Type what to compare the cells with.");
            return;
        }
        if test.numeric() && values.iter().any(|v| number(v).is_none()) {
            self.notice = Some("Type a number, an amount or a date.");
            return;
        }
        let (test, fill) = (*test, Some(*tint));
        let p = self.project_mut();
        let Rect { min, max } = p.range();
        p.tables[p.active.0].rules.push(Rule {
            area: [min.col, max.col, min.row, max.row],
            test,
            values,
            fill,
            color: None,
            bold: false,
        });
        self.draft.values = ["", ""].map(TextEdit::new);
        self.notice = None;
        self.changed();
        tx.instant();
    }

    fn rule_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.key == Key::Enter {
            self.add_rule(tx);
        }
        ev.key == Key::Enter
    }
}

/// The inspector's rules for the selected cells, and the one being made.
pub(super) fn section(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let (i, range) = (p.active.0, p.range());
    let small = |label: String, ink| text(label).font(font(12.0, 500.0)).color(ink).truncate();
    let meets = |r: Rect| {
        let across = r.min.col <= range.max.col && range.min.col <= r.max.col;
        across && r.min.row <= range.max.row && range.min.row <= r.max.row
    };
    let rules = p.tables[i].rules.iter().enumerate();
    let rules = rules
        .filter(|(_, rule)| meets(rule.rect()))
        .map(|(n, rule)| {
            let ink = rule
                .color
                .map_or_else(|| t.text_on(rule.fill), |c| t.ink(c));
            let remove = el()
                .key(format!("rule-remove-{n}"))
                .role("button")
                .label(format!("Remove rule {}", rule.describe()))
                .size(20.0, 20.0)
                .radius(4.0)
                .center()
                .hover(t.hover)
                .cursor(Cursor::Pointer)
                .child(icon(&icons::CLOSE, 12.0).color(ink))
                .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                    s.project_mut().tables[i].rules.remove(n);
                    s.changed();
                    tx.instant();
                });
            row()
                .key(format!("rule-{n}"))
                .help(format!("Applies to {}", rule.rect()))
                .w_full()
                .h(26.0)
                .pl(8.0)
                .pr(3.0)
                .items_center()
                .radius(6.0)
                .fill(rule.fill.map_or(t.field, |fill| t.fill(fill)))
                .child(small(rule.describe(), ink).grow(1.0))
                .child(remove)
        });
    let test = s.draft.test;
    let choose = row()
        .key("rule-test")
        .role("button")
        .label(format!("Highlight cells: {}", test.title()))
        .w_full()
        .h(28.0)
        .px(8.0)
        .items_center()
        .radius(6.0)
        .fill(t.field)
        .hover(t.hover)
        .cursor(Cursor::Pointer)
        .child(small(test.title().into(), t.text).grow(1.0))
        .child(icon(&icons::CHEVRON, 14.0).color(t.muted))
        .on_press(move |_: &mut Canvas, tx: &mut Tx| {
            let menu = Test::ALL.iter().enumerate();
            let menu = menu.fold(PopupMenu::new(), |menu, (n, &(kind, title))| {
                let menu = if n == 8 || n == 12 {
                    menu.separator()
                } else {
                    menu
                };
                menu.item(PopupItem::new(title, title).checked(kind == test))
            });
            tx.popup_menu(menu, "rule-test", |s: &mut Canvas, id, tx| {
                let chosen = Test::ALL.iter().find(|(_, title)| Some(*title) == id);
                if let Some((test, _)) = chosen {
                    s.draft.test = *test;
                    tx.focus("rule-value-0", false);
                    tx.instant();
                }
            });
        });
    let fields = (0..test.values()).map(|n| {
        let label = if n == 0 { "Value" } else { "And" };
        text_input(&s.draft.values[n], font(12.0, 400.0))
            .key(format!("rule-value-{n}"))
            .label(label)
            .placeholder(label, t.muted)
            .single_line()
            .align_y(Align::Center)
            .grow(1.0)
            .min_w(0.0)
            .h(28.0)
            .px(8.0)
            .radius(6.0)
            .fill(t.field)
            .color(t.text)
            .on_edit(move |s: &mut Canvas| &mut s.draft.values[n])
            .on_input_key(Canvas::rule_key)
    });
    let tints = [
        Tint::Red,
        Tint::Orange,
        Tint::Yellow,
        Tint::Green,
        Tint::Blue,
        Tint::Purple,
    ];
    let tints = tints.map(|tint| {
        ui::tint_button(t, true, Some(s.draft.tint), Some(tint))
            .key(format!("rule-tint-{}", tint.name()))
            .size(24.0, 24.0)
            .radius(12.0)
            .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                s.draft.tint = tint;
                tx.instant();
            })
    });
    let add = el()
        .key("rule-add")
        .role("button")
        .label("Add rule")
        .w_full()
        .h(28.0)
        .center()
        .radius(6.0)
        .fill(t.field)
        .hover(t.hover)
        .press(t.press)
        .cursor(Cursor::Pointer)
        .child(small("Add Rule".into(), t.text))
        .on_press(Canvas::add_rule);
    col()
        .w_full()
        .gap(6.0)
        .children(rules)
        .child(choose)
        .child(row().w_full().gap(6.0).children(fields))
        .child(row().w_full().gap(12.0).children(tints))
        .child(add)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_test_looks_at_numbers_or_at_what_a_cell_shows() {
        let rule = |test, values: &[&str]| Rule {
            area: [0; 4],
            test,
            values: values.iter().map(|v| (*v).into()).collect(),
            fill: None,
            color: None,
            bold: false,
        };
        let five = (Value::Num(5.0), "$5.00");
        let word = (Value::text("Open"), "Open");
        let none = (Value::Empty, "");
        for (test, values, passes) in [
            (Test::More, &["$4"][..], [true, false, false]),
            (Test::AtLeast, &["5"], [true, false, false]),
            (Test::Less, &["5"], [false; 3]),
            (Test::AtMost, &["5"], [true, false, false]),
            (Test::Is, &["5.0"], [true, false, false]),
            (Test::Is, &["open"], [false, true, false]),
            // A rule about a number leaves text alone, and the other way round.
            (Test::IsNot, &["6"], [true, false, false]),
            (Test::Is, &["'5"], [false; 3]),
            (Test::IsNot, &["done"], [true, true, false]),
            (Test::Between, &["9", "1"], [true, false, false]),
            (Test::Outside, &["1", "4"], [true, false, false]),
            (Test::Contains, &["5.0"], [true, false, false]),
            (Test::Contains, &["PE"], [false, true, false]),
            (Test::Contains, &["o?e*"], [false, true, false]),
            (Test::Contains, &["o~?e"], [false; 3]),
            (Test::Lacks, &["pe"], [true, false, true]),
            (Test::Starts, &["$"], [true, false, false]),
            (Test::Ends, &["EN"], [false, true, false]),
            (Test::Empty, &[], [false, false, true]),
            (Test::Filled, &[], [true, true, false]),
        ] {
            let rule = rule(test, values);
            let got = [&five, &word, &none].map(|(value, shown)| rule.passes(value, shown));
            assert_eq!(got, passes, "{}", rule.describe());
        }
        let billion = rule(Test::Is, &["1000000000"]);
        assert!(!billion.passes(&Value::Num(1_000_000_000.5), "$1,000,000,000.50"));
    }
}
