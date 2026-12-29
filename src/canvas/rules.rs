//! Cells that stand out by themselves: rules that color cells whose value passes a test.

mod compare;
pub(super) mod dates;
pub(super) mod population;
pub(super) use compare::Comparison;

use super::{Canvas, Table, charts};
use crate::engine::functions::contains;
use crate::engine::value::parse_literal;
use crate::engine::{Pos, Rect, Splice, Style, Tint, Value};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{
    Align, Color, Cursor, El, Key, KeyEvent, PopupItem, PopupMenu, TextEdit, Tx, col, el, icon,
    row, text, text_input,
};
use serde::{Deserialize, Serialize};

#[cfg(test)]
thread_local! {
    pub(super) static NUMBER_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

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
    Exact,
    Empty,
    Filled,
    Today,
    ThisWeek,
    ThisMonth,
    ThisYear,
    LastDays,
    Top,
    Bottom,
}

impl Test {
    /// With the words the inspector uses, in its order. A line goes before the text tests.
    pub(super) const ALL: [(Self, &'static str); 22] = [
        (Self::More, "Greater than"),
        (Self::AtLeast, "At least"),
        (Self::Less, "Less than"),
        (Self::AtMost, "At most"),
        (Self::Between, "Between"),
        (Self::Outside, "Not between"),
        (Self::Is, "Equal to"),
        (Self::IsNot, "Not equal to"),
        (Self::Exact, "Matches Exactly"),
        (Self::Contains, "Contains"),
        (Self::Lacks, "Doesn’t contain"),
        (Self::Starts, "Starts with"),
        (Self::Ends, "Ends with"),
        (Self::Empty, "Is empty"),
        (Self::Filled, "Isn’t empty"),
        (Self::Today, "Today"),
        (Self::ThisWeek, "This Week"),
        (Self::ThisMonth, "This Month"),
        (Self::ThisYear, "This Year"),
        (Self::LastDays, "In the Last Days"),
        (Self::Top, "Top Values"),
        (Self::Bottom, "Bottom Values"),
    ];

    fn title(self) -> &'static str {
        let known = Self::ALL.iter().find(|(test, _)| *test == self);
        known.map_or("", |(_, title)| title)
    }

    /// How many values it compares with.
    pub(super) fn values(self) -> usize {
        match self {
            Self::Empty
            | Self::Filled
            | Self::Today
            | Self::ThisWeek
            | Self::ThisMonth
            | Self::ThisYear => 0,
            Self::Between | Self::Outside => 2,
            _ => 1,
        }
    }

    fn numeric(self) -> bool {
        use Test::{AtLeast, AtMost, Between, Less, More, Outside};
        matches!(self, More | AtLeast | Less | AtMost | Between | Outside)
    }

    pub(super) fn relative(self) -> bool {
        matches!(
            self,
            Self::Today | Self::ThisWeek | Self::ThisMonth | Self::ThisYear | Self::LastDays
        )
    }

    pub(super) fn population(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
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
    #[cfg(test)]
    NUMBER_READS.with(|count| count.set(count.get() + 1));
    match parse_literal(typed).0 {
        Value::Num(n) => Some(n),
        _ => None,
    }
}

/// Whether a cell passes a test against these values, given as someone typed them.
pub(super) fn passes(test: Test, values: &[String], value: &Value, shown: &str) -> bool {
    if test == Test::Exact {
        return values.first().is_some_and(|text| text == shown);
    }
    if test.relative() {
        return Comparison::new(test, values).passes(value, shown);
    }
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
        Test::Exact => unreachable!(),
        Test::Empty => text.is_empty(),
        Test::Filled => !text.is_empty(),
        Test::Today | Test::ThisWeek | Test::ThisMonth | Test::ThisYear | Test::LastDays => {
            unreachable!()
        }
        Test::Top | Test::Bottom => false,
    }
}

pub(super) fn describe(test: Test, values: &[String]) -> String {
    if matches!(test, Test::Top | Test::Bottom) {
        return format!(
            "{} {} Values",
            if test == Test::Top { "Top" } else { "Bottom" },
            values.first().map_or("", String::as_str)
        );
    }
    if test == Test::Exact {
        return format!(
            "Matches Exactly “{}”",
            values.first().map_or("", String::as_str)
        );
    }
    if test == Test::LastDays {
        return format!(
            "In the Last {} Days",
            values.first().map_or("", String::as_str)
        );
    }
    format!("{} {}", test.title(), values.join(" and "))
        .trim()
        .into()
}

impl Rule {
    fn rect(&self) -> Rect {
        let [left, right, top, bottom] = self.area;
        Rect::new(Pos::new(left, top), Pos::new(right, bottom))
    }

    #[cfg(test)]
    fn passes(&self, value: &Value, shown: &str) -> bool {
        passes(self.test, &self.values, value, shown)
    }

    fn describe(&self) -> String {
        describe(self.test, &self.values)
    }
}

impl Table {
    /// Prepare comparisons once for all the visible cells of a table.
    pub(super) fn highlighter(
        &self,
        results: &super::calc::Results,
        i: usize,
    ) -> impl Fn(Pos, &Value, &str, &mut Style) + '_ {
        let rules: Vec<_> = self
            .rules
            .iter()
            .map(|rule| {
                (
                    rule,
                    Comparison::new(rule.test, &rule.values),
                    rule.test
                        .population()
                        .then(|| results.population(self, i, rule.area, true)),
                )
            })
            .collect();
        move |at, value, shown, style| {
            let mut matches = rules.iter().filter(|(rule, _, _)| rule.rect().contains(at));
            if let Some(rule) = matches
                .find(|(_, compare, stats)| {
                    stats.as_ref().map_or_else(
                        || compare.passes(value, shown),
                        |stats| {
                            stats.rows.contains(&at.row)
                                && at.col >= u32::from(self.header_col)
                                && !self.hidden_rows.contains(&at.row)
                                && compare.population(stats, value)
                        },
                    )
                })
                .map(|(rule, _, _)| *rule)
            {
                style.fill = rule.fill.or(style.fill);
                style.color = rule.color.or(style.color);
                style.bold |= rule.bold;
            }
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

/// A comparison someone is making, for a rule that colors cells or one that filters rows.
pub(super) struct Draft {
    test: Test,
    values: [TextEdit; 2],
    before: (Test, [String; 2]),
    origin: Option<uuid::Uuid>,
}

impl Default for Draft {
    fn default() -> Self {
        Self::of(Test::default(), &[])
    }
}

impl Draft {
    pub(super) fn of(test: Test, values: &[String]) -> Self {
        let before = [0, 1].map(|i| values.get(i).cloned().unwrap_or_default());
        Self {
            test,
            values: before.clone().map(TextEdit::new),
            before: (test, before),
            origin: None,
        }
    }

    pub(super) fn edited(&self, canvas: uuid::Uuid) -> bool {
        self.origin == Some(canvas)
            && (self.test != self.before.0
                || self
                    .values
                    .iter()
                    .take(self.test.values())
                    .zip(&self.before.1)
                    .any(|(a, b)| &a.text != b))
    }

    pub(super) fn applied(&mut self) {
        self.before = (self.test, [0, 1].map(|i| self.values[i].text.clone()));
    }

    /// The test and its values, or what is missing.
    pub(super) fn read(&self) -> Result<(Test, Vec<String>), &'static str> {
        let values = self.values.iter().take(self.test.values());
        let values: Vec<_> = values
            .map(|v| {
                if self.test == Test::Exact {
                    v.text.to_string()
                } else {
                    v.text.trim().to_owned()
                }
            })
            .collect();
        if values.iter().any(String::is_empty) {
            return Err("Type what to compare the cells with.");
        }
        if self.test == Test::LastDays && dates::days(&values).is_none() {
            return Err("Enter a whole number of days from 1 to 36,500.");
        }
        if matches!(self.test, Test::Top | Test::Bottom) && population::count(&values).is_none() {
            return Err("Enter a whole number of values from 1 to 200,000.");
        }
        if self.test.numeric() && values.iter().any(|v| number(v).is_none()) {
            return Err("Type a number, an amount or a date.");
        }
        Ok((self.test, values))
    }

    /// The menu of tests and the fields for its values. Return in a field is `done`.
    pub(super) fn fields(
        &self,
        t: &Theme,
        name: &'static str,
        about: &str,
        of: fn(&mut Canvas) -> &mut Self,
        done: fn(&mut Canvas, &mut Tx),
    ) -> [El; 2] {
        let test = self.test;
        let choose = row()
            .key(format!("{name}-test"))
            .role("button")
            .focusable(true)
            .label(format!("{about}: {}", test.title()))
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
                    let menu = match n {
                        8 | 13 | 15 | 20 => menu.separator(),
                        _ => menu,
                    };
                    menu.item(PopupItem::new(title, title).checked(kind == test))
                });
                tx.popup_menu(
                    menu,
                    format!("{name}-test"),
                    move |s: &mut Canvas, id, tx| {
                        let chosen = Test::ALL.iter().find(|(_, title)| Some(*title) == id);
                        if let Some((test, _)) = chosen {
                            let canvas = s.project().id;
                            let draft = of(s);
                            draft.origin = Some(canvas);
                            draft.test = *test;
                            draft.focus(name, tx);
                            tx.instant();
                        }
                    },
                );
            });
        let fields = (0..test.values()).map(|n| {
            let label = if matches!(test, Test::Top | Test::Bottom) {
                "Count"
            } else if test == Test::LastDays {
                "Days"
            } else if n == 0 {
                "Value"
            } else {
                "And"
            };
            text_input(&self.values[n], font(12.0, 400.0))
                .key(format!("{name}-value-{n}"))
                .label(format!("{about}: {label}"))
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
                .on_edit(move |s: &mut Canvas| &mut of(s).values[n])
                .on_input_change(move |s: &mut Canvas, _| {
                    let canvas = s.project().id;
                    of(s).origin = Some(canvas);
                })
                .on_input_key(move |s: &mut Canvas, ev: &KeyEvent, tx: &mut Tx| {
                    if ev.key == Key::Enter {
                        done(s, tx);
                    }
                    ev.key == Key::Enter
                })
        });
        [choose, row().w_full().gap(6.0).children(fields)]
    }

    pub(super) fn focus(&self, name: &str, tx: &mut Tx) {
        let empty = self.test.values() == 0;
        let field = if empty { "add" } else { "value-0" };
        tx.scroll_into_view(format!("{name}-{field}"));
        tx.focus(format!("{name}-{field}"), empty);
    }
}

pub(super) fn small(label: String, ink: Color) -> El {
    text(label).font(font(12.0, 500.0)).color(ink).truncate()
}

/// A wide button that finishes what is above it.
pub(super) fn finish(t: &Theme, key: &'static str, label: &'static str) -> El {
    el().key(key)
        .role("button")
        .focusable(true)
        .label(label)
        .w_full()
        .h(28.0)
        .center()
        .radius(6.0)
        .fill(t.field)
        .hover(t.hover)
        .press(t.press)
        .cursor(Cursor::Pointer)
        .child(small(label.into(), t.text))
}

/// The button that takes a rule away.
pub(super) fn remove(t: &Theme, key: String, what: &str, ink: Color) -> El {
    el().key(key)
        .role("button")
        .label(format!("Remove {what}"))
        .focusable(true)
        .size(24.0, 24.0)
        .radius(5.0)
        .center()
        .hover(t.hover)
        .cursor(Cursor::Pointer)
        .child(icon(&icons::CLOSE, 12.0).color(ink))
}

impl Canvas {
    pub(super) fn show_rules(&mut self, tx: &mut Tx) {
        (self.inspector, self.organizing) = (true, true);
        tx.scroll_into_view("rule-add");
        self.draft.focus("rule", tx);
        tx.instant();
    }

    fn add_rule(&mut self, tx: &mut Tx) {
        if self.is_fixed(tx) {
            return;
        }
        let (test, values) = match self.draft.read() {
            Ok(rule) => rule,
            Err(missing) => return self.notice = Some(missing),
        };
        let fill = Some(self.rule_tint);
        let p = self.project_mut();
        for Rect { min, max } in p.ranges() {
            p.tables[p.active.0].rules.push(Rule {
                area: [min.col, max.col, min.row, max.row],
                test,
                values: values.clone(),
                fill,
                color: None,
                bold: false,
            });
        }
        self.draft = Draft::of(test, &[]);
        self.notice = None;
        tx.scroll_into_view("rule-add");
        tx.focus("rule-add", true);
        self.changed();
        tx.instant();
    }
}

/// The inspector's rules for the selected cells, and the one being made.
pub(super) fn section(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let (i, parts) = (p.active.0, p.ranges());
    let meets = |r: Rect| {
        parts.iter().any(|range| {
            let across = r.min.col <= range.max.col && range.min.col <= r.max.col;
            across && r.min.row <= range.max.row && range.min.row <= r.max.row
        })
    };
    let rules = p.tables[i].rules.iter().enumerate();
    let rules = rules
        .filter(|(_, rule)| meets(rule.rect()))
        .map(|(n, rule)| {
            let ink = rule
                .color
                .map_or_else(|| t.text_on(rule.fill), |c| t.ink(c));
            let what = format!("rule {}", rule.describe());
            let remove = remove(t, format!("rule-remove-{n}"), &what, ink).on_press(
                move |s: &mut Canvas, tx: &mut Tx| {
                    s.project_mut().tables[i].rules.remove(n);
                    s.changed();
                    tx.instant();
                },
            );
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
    let of: fn(&mut Canvas) -> &mut Draft = |s| &mut s.draft;
    let [choose, fields] = s
        .draft
        .fields(t, "rule", "Highlight Cells", of, Canvas::add_rule);
    let tints = [
        Tint::Red,
        Tint::Orange,
        Tint::Yellow,
        Tint::Green,
        Tint::Blue,
        Tint::Purple,
    ];
    let tints = tints.map(|tint| {
        ui::tint_button(t, true, Some(s.rule_tint), Some(tint))
            .key(format!("rule-tint-{}", tint.name()))
            .size(24.0, 24.0)
            .radius(12.0)
            .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                s.rule_tint = tint;
                tx.instant();
            })
    });
    let add = finish(t, "rule-add", "Add Rule")
        .on_press(Canvas::add_rule)
        .on_key(|s: &mut Canvas, ev, tx| {
            if ev.mods == rune::Mods::default()
                && (ev.key == Key::Enter || matches!(&ev.key, Key::Text(t) if t == " "))
            {
                s.add_rule(tx);
                return true;
            }
            false
        });
    col()
        .w_full()
        .gap(6.0)
        .children(rules)
        .child(choose)
        .child(fields)
        .child(
            row()
                .role("group")
                .label("Highlight Color")
                .w_full()
                .gap(12.0)
                .children(tints),
        )
        .child(add)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sp2_prepared_rules_match_the_original_predicate() {
        let mut table = Table::new("Rules", crate::engine::Sheet::default());
        let inputs = [
            "",
            "5",
            "-0.1",
            "12%",
            "Rent",
            "'5",
            "TRUE",
            "=1/0",
            "Jan 5, 2026",
        ];
        let mut seed = 73_u64;
        for row in 0..30 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            table.sheet.enter(
                Pos::new(0, row),
                inputs[(seed >> 32) as usize % inputs.len()],
            );
        }
        table.rows = 30;
        let mut results = super::super::calc::Results::default();
        results.run(std::slice::from_ref(&table));
        for (test, _) in Test::ALL {
            if test.population() {
                continue;
            }
            for values in [["5", "9"], ["Jan 1, 2026", "Jan 6, 2026"], ["'5", "rent"]] {
                table.rules = vec![Rule {
                    area: [0, 0, 0, 29],
                    test,
                    values: values.map(String::from).to_vec(),
                    fill: Some(Tint::Green),
                    color: None,
                    bold: false,
                }];
                let highlight = table.highlighter(&results, 0);
                for row in 0..30 {
                    let at = Pos::new(0, row);
                    let (value, shown) = (results.value(0, at), results.display(0, at));
                    let expected = table.rules[0].passes(&value, &shown);
                    let mut style = Style::default();
                    highlight(at, &value, &shown, &mut style);
                    assert_eq!(style.fill.is_some(), expected, "{test:?}, {shown}");
                }
            }
        }
    }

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
