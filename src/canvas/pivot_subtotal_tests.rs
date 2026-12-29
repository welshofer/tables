//! Totals of the groups within others, and which rows of its source a pivot table counts.

use super::persistence_tests::Workspace;
use super::pivot::{Every, How, Measure, ShowAs};
use super::*;
use crate::engine::Value;
use serde_json::json;

/// The example in Google's description of pivot tables, without the columns that it doesn't use.
pub(super) const PARTS: [[&str; 5]; 20] = [
    [
        "Item Category",
        "Model Number",
        "Quantity",
        "Region",
        "Salesperson",
    ],
    ["Wheel", "W-24", "4", "West", "Beth"],
    ["Door", "D-01X", "2", "South", "Amir"],
    ["Engine", "ENG-0134", "1", "North", "Carmen"],
    ["Frame", "FR-0B1", "8", "East", "Hannah"],
    ["Panel", "P-034", "4", "North", "Devyn"],
    ["Panel", "P-052", "7", "East", "Erik"],
    ["Wheel", "W-24", "11", "South", "Sheldon"],
    ["Engine", "ENG-0161", "2", "North", "Jessie"],
    ["Door", "D-01Y", "6", "West", "Armando"],
    ["Frame", "FR-0B1", "9", "South", "Yuliana"],
    ["Panel", "P-102", "15", "West", "Carmen"],
    ["Panel", "P-105", "13", "West", "Jessie"],
    ["Engine", "ENG-0211", "1", "North", "Amir"],
    ["Door", "D-01X", "2", "West", "Armando"],
    ["Frame", "FR-0B1", "6", "South", "Carmen"],
    ["Wheel", "W-25", "8", "South", "Hannah"],
    ["Wheel", "W-11", "13", "East", "Erik"],
    ["Door", "D-05", "7", "West", "Beth"],
    ["Frame", "FR-0B1", "8", "North", "Sheldon"],
];

const SHOPS: [[&str; 4]; 7] = [
    ["Region", "City", "Year", "Sales"],
    ["West", "Reno", "2025", "10"],
    ["West", "Reno", "2026", "20"],
    ["West", "Boise", "2025", "60"],
    ["East", "Boston", "2025", "5"],
    ["East", "Boston", "2026", "7"],
    ["East", "Albany", "2026", "8"],
];

/// A pivot table of a source by these columns, down and across, with the sum of another one.
fn grouped<const N: usize>(
    w: &mut Window,
    rows: &[[&str; N]],
    down: &'static [u32],
    across: &'static [u32],
    amount: u32,
) -> usize {
    let source = w.with_table("Source", rows);
    w.act("add-pivot");
    w.pivot(|p| {
        let field = |col: &u32| pivot::Group {
            col: *col,
            every: Every::Unique,
            sort: Default::default(),
            top: None,
            subtotals: true,
        };
        p.rows = down.iter().map(field).collect();
        p.cols = across.iter().map(field).collect();
        p.values = vec![Measure {
            col: amount,
            how: How::Sum,
            show_as: ShowAs::Values,
        }];
    });
    source
}

fn lines(w: &Window) -> Vec<String> {
    let rows = w.pivoted().into_iter();
    rows.map(|cells| cells.join("|")).collect()
}

#[test]
fn each_outer_group_has_its_total_below_it() {
    let file = Workspace::new();
    let mut w = file.open();
    grouped(&mut w, &PARTS, &[0, 1], &[3], 2);
    let shown = [
        "Item Category|Model Number|East|North|South|West|Grand Total",
        "Door|D-01X|||2|2|4",
        "|D-01Y||||6|6",
        "|D-05||||7|7",
        "Door Total||||2|15|17",
        "Engine|ENG-0134||1|||1",
        "|ENG-0161||2|||2",
        "|ENG-0211||1|||1",
        "Engine Total|||4|||4",
        "Frame|FR-0B1|8|8|15||31",
        "Frame Total||8|8|15||31",
        "Panel|P-034||4|||4",
        "|P-052|7||||7",
        "|P-102||||15|15",
        "|P-105||||13|13",
        "Panel Total||7|4||28|39",
        "Wheel|W-11|13||||13",
        "|W-24|||11|4|15",
        "|W-25|||8||8",
        "Wheel Total||13||19|4|36",
        "Grand Total||28|16|36|47|127",
    ];
    assert_eq!(lines(&w), shown);
    let t = w.rt.state.project().tables.last().unwrap();
    let bold = |row| t.sheet.style(Pos::new(0, row)).bold && t.sheet.style(Pos::new(6, row)).bold;
    assert_eq!((bold(4), bold(5)), (true, false));
    assert_eq!(
        (t.subtotal(4), t.subtotal(5), t.subtotal(20)),
        (Some(0), None, None)
    );
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    assert_eq!(lines(&file.open()), shown);
}

#[test]
fn subtotals_go_on_and_off_in_the_inspector_for_all_fields_or_for_one() {
    let mut w = Window::open();
    w.with_table("Shops", &SHOPS);
    w.act("add-pivot");
    assert!(
        w.rt.find("pivot-subtotals").is_none(),
        "there is only one level"
    );
    w.pivot(|p| {
        p.rows[0].col = 0;
        p.values.retain(|m| m.col == 3);
    });
    for col in ["1", "2"] {
        w.choose_group("pivot-add-rows", col);
    }
    let plain = lines(&w);
    assert!(!plain.concat().contains("West Total"));
    w.rt.click("pivot-subtotals");
    w.rt.frame(FRAME);
    let all = [
        "Region|City|Year|Sales (Sum)",
        "East|Albany|2026|8",
        "|Albany Total||8",
        "|Boston|2025|5",
        "||2026|7",
        "|Boston Total||12",
        "East Total|||20",
        "West|Boise|2025|60",
        "|Boise Total||60",
        "|Reno|2025|10",
        "||2026|20",
        "|Reno Total||30",
        "West Total|||90",
        "Grand Total|||110",
    ];
    assert_eq!(lines(&w), all);
    // Nothing is different after they were off for a while.
    let made = |w: &Window| {
        let p = w.rt.state.project();
        p.tables.last().unwrap().pivot.clone().unwrap()
    };
    let before = made(&w);
    for _ in 0..2 {
        w.rt.click("pivot-subtotals");
        w.rt.frame(FRAME);
    }
    assert!(made(&w).same_definition(&before));
    w.shortcut('z');
    w.shortcut('z');
    w.choose_group("pivot-rows-1", "subtotals");
    let outer = lines(&w);
    let outermost = |line: &&&str| {
        !["Albany Total", "Boston Total", "Boise Total", "Reno Total"]
            .iter()
            .any(|name| line.contains(name))
    };
    assert_eq!(
        outer,
        all.iter().filter(outermost).copied().collect::<Vec<_>>()
    );
    w.rt.click("pivot-rows-2");
    w.rt.frame(FRAME);
    assert!(
        w.rt.popup_menu().unwrap().find("subtotals").is_none(),
        "nothing is within it"
    );
    w.pick("up");
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(lines(&w), all);
    w.shortcut('z');
    assert_eq!(lines(&w), plain);
}

#[test]
fn a_plain_table_keeps_the_subtotals_with_the_names_around_them() {
    let mut w = Window::open();
    grouped(&mut w, &SHOPS, &[0, 1, 2], &[], 3);
    let i = w.rt.state.project().tables.len() - 1;
    w.pivot(|p| p.filter = vec![(0, filters::Keep::only("East".into()))]);
    let named = [
        "Region|City|Year|Sales (Sum)",
        "East|Albany|2026|8",
        "East|Albany Total||8",
        "East|Boston|2025|5",
        "East|Boston|2026|7",
        "East|Boston Total||12",
        "East Total|||20",
        "Grand Total|||20",
    ];
    w.pivot(|p| p.layout.repeat_names = true);
    assert_eq!(lines(&w), named);
    w.pivot(|p| p.layout.repeat_names = false);
    w.rt.update(|s, _| s.project_mut().selected = vec![i]);
    w.act("plain-table");
    assert!(w.table(i).pivot.is_none());
    assert_eq!(lines(&w), named);
}

#[test]
fn groups_across_have_their_totals_to_the_right() {
    let mut w = Window::open();
    grouped(&mut w, &SHOPS, &[1], &[0, 2], 3);
    let head =
        "City|East · 2025|East · 2026|East Total|West · 2025|West · 2026|West Total|Grand Total";
    let shown = [
        head,
        "Albany||8|8||||8",
        "Boise||||60||60|60",
        "Boston|5|7|12||||12",
        "Reno||||10|20|30|30",
        "Grand Total|5|15|20|70|20|90|110",
    ];
    assert_eq!(lines(&w), shown);
    w.pivot(|p| p.rows.clear());
    let t = w.rt.state.project().tables.last().unwrap();
    let totals: Vec<_> = (0..t.cols).filter(|col| t.is_subtotal(*col)).collect();
    assert_eq!(totals, [3, 6]);
}

/// Averages come from the rows themselves, and what compares a group with others leaves its
/// total out.
#[test]
fn a_subtotal_is_what_its_rows_give_together() {
    let mut w = Window::open();
    grouped(&mut w, &SHOPS, &[0, 1], &[], 3);
    let amounts = |w: &mut Window, how, show_as| -> Vec<Option<f64>> {
        w.pivot(|p| (p.values[0].how, p.values[0].show_as) = (how, show_as));
        let p = w.rt.state.project();
        let i = p.tables.len() - 1;
        let value = |row| match p.results.value(i, Pos::new(2, row)) {
            Value::Num(n) => Some((n * 1000.0).round() / 1000.0),
            _ => None,
        };
        (1..p.tables[i].rows).map(value).collect()
    };
    // Albany, Boston, East, Boise, Reno, West and all.
    let some = |all: [f64; 7]| all.map(Some).to_vec();
    let sums = [8.0, 12.0, 20.0, 60.0, 30.0, 90.0, 110.0];
    assert_eq!(amounts(&mut w, How::Sum, ShowAs::Values), some(sums));
    let averages = [8.0, 6.0, 6.667, 60.0, 15.0, 30.0, 18.333];
    assert_eq!(
        amounts(&mut w, How::Average, ShowAs::Values),
        some(averages)
    );
    let shares = sums.map(|n| (n / 0.11).round() / 1000.0);
    assert_eq!(amounts(&mut w, How::Sum, ShowAs::GrandTotal), some(shares));
    let parts = [0.4, 0.6, 0.182, 0.667, 0.333, 0.818, 1.0];
    assert_eq!(amounts(&mut w, How::Sum, ShowAs::ParentGroup), some(parts));
    let running = [8.0, 20.0, 20.0, 60.0, 90.0, 90.0, 110.0];
    assert_eq!(
        amounts(&mut w, How::Sum, ShowAs::RunningTotal),
        some(running)
    );
    let leaves = |all: [f64; 4]| {
        let [a, b, c, d] = all.map(Some);
        vec![a, b, None, c, d, None, None]
    };
    assert_eq!(
        amounts(&mut w, How::Sum, ShowAs::Rank),
        leaves([2.0, 1.0, 1.0, 2.0])
    );
    let steps = amounts(&mut w, How::Sum, ShowAs::Difference);
    assert_eq!(
        steps,
        [None, Some(4.0), None, None, Some(-30.0), None, None]
    );
}

#[test]
fn nothing_counts_a_group_again_with_its_subtotal() {
    let mut w = Window::open();
    grouped(&mut w, &SHOPS, &[0, 1], &[], 3);
    w.tool("add-chart");
    let cities = [
        "East · Albany",
        "East · Boston",
        "West · Boise",
        "West · Reno",
    ];
    assert_eq!(charts::categories(w.rt.state.project(), 0), cities);
    // One that shows a subtotal alone keeps it.
    let i = w.rt.state.project().tables.len() - 1;
    let alone = Rect::new(Pos::new(0, 3), Pos::new(2, 3));
    assert_eq!(charts::plotted(w.rt.state.project(), i, alone), [3]);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        (p.chart, p.selected) = (None, vec![i]);
    });
    w.act("plain-table");
    assert!(w.table(i).pivot.is_some());
    let why = w.rt.state.notice.unwrap();
    assert!(why.contains("Turn off Subtotals first"), "{why}");
    w.act("add-pivot");
    w.pivot(|p| p.values.retain(|m| m.col == 2));
    assert_eq!(lines(&w).last().unwrap(), "Grand Total|110");
    // Nor is it once the chart is gone and only the other pivot table reads it.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.charts[0].unlink();
        p.selected = vec![i];
    });
    w.act("plain-table");
    assert!(w.table(i).pivot.is_some());
    // Without its source it becomes one, and what reads it goes on with the same amounts.
    w.rt.update(|s, tx| {
        s.project_mut().selected = vec![i - 1];
        s.delete_tables(tx);
    });
    let (plain, other) = (w.table(i - 1), w.table(i));
    assert!(plain.pivot.is_none() && other.pivot.is_some());
    assert_eq!(plain.rows, 6);
    assert_eq!(lines(&w).last().unwrap(), "Grand Total|110");
    w.shortcut('z');
    assert_eq!(w.table(i).rows, 8);
    assert_eq!(lines(&w).last().unwrap(), "Grand Total|110");
    // A chart still knows which groups are around those that it shows.
    w.rt.update(|s, _| s.project_mut().selected = vec![i]);
    w.tool("add-chart");
    let n = w.rt.state.project().charts.len() - 1;
    assert_eq!(charts::categories(w.rt.state.project(), n), cities);
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        (p.chart, p.selected) = (None, vec![i - 1]);
        s.delete_tables(tx);
    });
    assert_eq!(charts::categories(w.rt.state.project(), n), cities);
}

#[test]
fn charts_of_some_groups_keep_them_when_subtotals_come_and_go() {
    let mut w = Window::open();
    grouped(&mut w, &SHOPS, &[0, 1], &[], 3);
    let turn = |w: &mut Window, on: bool| {
        w.pivot(|p| p.rows[0].subtotals = on);
    };
    turn(&mut w, false);
    let i = w.rt.state.project().tables.len() - 1;
    let shown = |w: &Window| {
        let p = w.rt.state.project();
        let all = (0..p.charts.len()).map(|n| charts::categories(p, n));
        all.collect::<Vec<_>>()
    };
    let chart = |w: &mut Window, rows: [u32; 2]| {
        w.go(i, 0, rows[0]);
        w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(2, rows[1])));
        w.tool("add-chart");
    };
    for rows in [[0, 3], [2, 4], [3, 3], [5, 5]] {
        chart(&mut w, rows);
    }
    let some = [
        vec!["East · Albany", "East · Boston", "West · Boise"],
        vec!["East · Boston", "West · Boise", "West · Reno"],
        vec!["West · Boise"],
        vec!["Grand Total"],
    ];
    assert_eq!(shown(&w), some);
    turn(&mut w, true);
    assert_eq!(shown(&w), some);
    chart(&mut w, [6, 6]);
    assert_eq!(shown(&w)[4], ["West Total"]);
    turn(&mut w, false);
    assert_eq!(shown(&w)[..4], some);
    // Its subtotal is gone, so it shows nothing else instead.
    assert!(w.rt.state.project().charts[4].unlinked);
}

#[test]
fn a_subtotal_shows_its_source_rows() {
    let mut w = Window::open();
    grouped(&mut w, &SHOPS, &[0, 1], &[], 3);
    let i = w.rt.state.project().tables.len() - 1;
    w.menu(&format!("table-{i}-C4"), "pivot-source-rows");
    let copy = w.rt.state.project().tables.len() - 1;
    let t = w.table(copy);
    assert_eq!((copy, t.rows), (i + 1, 4));
    let regions: Vec<_> = (1..4)
        .map(|row| t.sheet.input(Pos::new(0, row)).to_owned())
        .collect();
    assert_eq!(regions, ["East"; 3]);
}

#[test]
fn agents_ask_for_subtotals() {
    let mut w = Window::open();
    w.with_table("Shops", &SHOPS);
    let rows = w.summary(json!({"table": "Shops",
        "rows": [{"column": "Region", "subtotals": true}, "City"],
        "values": [{"column": "Sales", "how": "sum"}]}));
    assert_eq!(rows[3], "East Total |  | 20");
    let plain = w.summary(json!({"table": "Shops", "rows": ["Region", "City"],
        "values": [{"column": "Sales", "how": "sum"}]}));
    assert_eq!((rows.len(), plain.len()), (8, 6));
    let dated = [
        ["Day", "Amount"],
        ["1/5/2025", "1"],
        ["1/20/2026", "2"],
        ["4/1/2026", "4"],
    ];
    w.with_table("Dated", &dated);
    let mut by = |every: &str| {
        w.summary(
            json!({"table": "Dated", "rows": [{"column": "Day", "every": every}],
            "values": [{"column": "Amount", "how": "sum"}]}),
        )
    };
    assert_eq!(
        by("month_of_year")[1..],
        ["January | 3", "April | 4", "Grand Total | 7"]
    );
    assert_eq!(
        by("quarter_of_year")[1..],
        ["Q1 | 3", "Q2 | 4", "Grand Total | 7"]
    );
}

/// What a sheet has around its records: a title above them, and sums and other notes below.
const BUDGET: [[&str; 3]; 9] = [
    ["Budget 2026", "", ""],
    ["Category", "Haus", "Cabin"],
    ["Food", "10", "1"],
    ["Rent", "20", "2"],
    ["Food", "30", "3"],
    ["Total", "=SUM(B3:B5)", "=SUM(C3:C5)"],
    ["Service", "100", "200"],
    ["", "", ""],
    ["Service", "300", ""],
];

#[test]
fn source_rows_choose_where_the_records_are() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table("Budget", &BUDGET);
    w.rt.update(|s, _| s.project_mut().tables[i].sheet.header = false);
    w.act("add-pivot");
    w.pivot(|p| {
        p.rows[0].col = 0;
        p.values = [1, 2]
            .map(|col| Measure {
                col,
                how: How::Sum,
                show_as: ShowAs::Values,
            })
            .to_vec();
    });
    assert!(lines(&w).iter().any(|line| line == "Service|400|200"));
    let say = |w: &mut Window, rows: &str| {
        w.rt.click("pivot-span");
        w.rt.frame(FRAME);
        w.keys(&format!("{rows}\n"));
    };
    say(&mut w, "2-5");
    let right = [
        "Category|Haus (Sum)|Cabin (Sum)",
        "Food|40|4",
        "Rent|20|2",
        "Grand Total|60|6",
    ];
    assert_eq!(lines(&w), right);
    assert_eq!(w.table(i + 1).pivot.as_ref().unwrap().span, Some([1, 4]));
    // What can't be right is said, and changes nothing.
    for wrong in ["5-2", "2", "x-3", "0-4", "12-14"] {
        say(&mut w, wrong);
        assert!(
            w.rt.state
                .notice
                .is_some_and(|why| why.contains("such as 1-40")),
            "{wrong}"
        );
        assert_eq!(lines(&w), right);
        w.press(Key::Escape);
    }
    // Neither does Return in a field that nobody changed.
    let steps = w.rt.state.history.serial;
    w.rt.click("pivot-span");
    w.rt.frame(FRAME);
    w.press(Key::Enter);
    assert_eq!(w.rt.state.history.serial, steps);
    // The field stays that of the source while there is a filter.
    w.pivot(|p| p.filter = vec![(0, filters::Keep::Without(Default::default()))]);
    say(&mut w, "2-4");
    assert_eq!(lines(&w).last().unwrap(), "Grand Total|30|3");
    say(&mut w, "2-end");
    let open = Some([1, pivot::OPEN]);
    assert_eq!(w.table(i + 1).pivot.as_ref().unwrap().span, open);
    assert_eq!(lines(&w).last().unwrap(), "Grand Total|520|212");
    w.shortcut('z');
    w.shortcut('z');
    w.pivot(|p| p.filter.clear());
    assert_eq!(lines(&w), right);
    // A copy has the rows as they are when it is pasted.
    w.rt.update(|s, _| s.project_mut().selected = vec![i + 1]);
    w.shortcut('c');
    w.go(i, 0, 0);
    w.act("row-above");
    w.rt.update(|s, _| s.project_mut().selected = vec![i + 1]);
    w.shortcut('v');
    assert_eq!(
        (w.rt.state.project().tables.len(), lines(&w).len()),
        (i + 3, 4)
    );
    assert_eq!(lines(&w), right);
    w.shortcut('z');
    w.shortcut('z');
    // What someone chooses for the original since then is not for the copy.
    w.rt.update(|s, _| s.project_mut().selected = vec![i + 1]);
    w.shortcut('c');
    say(&mut w, "2-3");
    w.rt.update(|s, _| s.project_mut().selected = vec![i + 1]);
    w.shortcut('v');
    assert_eq!(lines(&w), right);
    w.shortcut('z');
    w.shortcut('z');
    // Rows that are added or deleted move it along.
    w.go(i, 0, 0);
    w.act("row-above");
    w.go(i, 0, 4);
    w.act("row-below");
    for (col, input) in [(0, "Food\n"), (1, "500\n")] {
        w.go(i, col, 5);
        w.keys(input);
    }
    w.go(i, 0, 3);
    w.act("delete-rows");
    let span = |w: &Window| w.table(i + 1).pivot.as_ref().unwrap().span;
    assert_eq!(span(&w), Some([2, 5]));
    assert_eq!(
        lines(&w)[1..],
        ["Food|530|3", "Rent|20|2", "Grand Total|550|5"]
    );
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let mut w = file.open();
    assert_eq!((lines(&w).len(), span(&w)), (4, Some([2, 5])));
    w.rt.update(|s, _| s.project_mut().selected = vec![i + 1]);
    w.rt.frame(FRAME);
    say(&mut w, "all");
    assert_eq!(span(&w), None);
    w.shortcut('z');
    assert_eq!(span(&w), Some([2, 5]));
}

#[test]
fn a_row_that_moves_among_the_source_rows_joins_them_and_none_drops_out() {
    let mut w = Window::open();
    let rows = [
        ["Item", "Amount"],
        ["A", "1"],
        ["B", "2"],
        ["C", "4"],
        ["D", "8"],
    ];
    let i = w.with_table("Amounts", &rows);
    w.act("add-pivot");
    w.pivot(|p| p.span = Some([0, 3]));
    let mut move_up = |row: u32| {
        w.go(i, 0, row);
        w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, row)));
        w.act("move-rows-up");
        let sheet = &w.table(i).sheet;
        let order = (1..5).map(|row| sheet.input(Pos::new(0, row)).to_owned());
        (order.collect::<String>(), lines(&w).last().unwrap().clone())
    };
    assert_eq!(move_up(3), ("ACBD".into(), "Grand Total|7".into()));
    assert_eq!(move_up(4), ("ACDB".into(), "Grand Total|15".into()));
}

/// They grow with a row that joins its category among them, as the range of a formula does.
#[test]
fn source_rows_follow_rows_to_their_categories() {
    let mut w = Window::open();
    let rows = [
        ["Region", "Amount", ""],
        ["East", "1", "=SUM(B2:B6)"],
        ["East", "2", ""],
        ["West", "4", ""],
        ["West", "8", ""],
        ["West", "16", ""],
        ["", "32", ""],
    ];
    let i = w.with_table("Amounts", &rows);
    w.act("add-pivot");
    w.pivot(|p| {
        p.span = Some([0, 5]);
        p.values.retain(|m| m.col == 1);
    });
    assert_eq!(lines(&w).last().unwrap(), "Grand Total|31");
    w.go(i, 0, 1);
    w.act("add-category");
    w.go(i, 0, 6);
    w.keys("East\n");
    let p = w.rt.state.project();
    assert_eq!(p.results.display(i, Pos::new(1, 3)), "32");
    assert_eq!(p.results.display(i, Pos::new(2, 1)), "63");
    assert_eq!(lines(&w).last().unwrap(), "Grand Total|63");
    // Headings among the rows can only stay where they are.
    w.pivot(|p| p.span = Some([2, pivot::OPEN]));
    w.go(i, 0, 1);
    w.keys("West\n");
    let why = w.rt.state.notice.unwrap_or_default();
    assert!(why.contains("Source Rows"), "{why}");
}

/// Only rows that count can make a pivot table depend on itself.
#[test]
fn a_pivot_table_can_be_read_below_its_source_rows_and_not_among_them() {
    let mut w = Window::open();
    let rows = [
        ["Item", "Amount"],
        ["A", "1"],
        ["B", "2"],
        ["", ""],
        ["Twice", ""],
    ];
    let i = w.with_table("Amounts", &rows);
    w.act("add-pivot");
    w.pivot(|p| p.span = Some([0, 2]));
    w.go(i, 1, 4);
    w.keys("='Amounts Pivot'::B4*2\n");
    assert_eq!(w.rt.state.project().results.display(i, Pos::new(1, 4)), "6");
    assert_eq!(lines(&w).last().unwrap(), "Grand Total|3");
    w.rt.update(|s, _| s.project_mut().tables[i].footer = true);
    w.pivot(|p| p.span = Some([0, 4]));
    assert!(w.table(i + 1).failed);
    let first = lines(&w).concat();
    assert!(first.contains("its source reads it"), "{first}");
    w.pivot(|_| ());
    assert_eq!(lines(&w).concat(), first);
}

#[test]
fn a_copy_of_the_source_rows_has_the_headings_that_count() {
    let mut w = Window::open();
    let i = w.with_table("Budget", &BUDGET);
    w.act("add-pivot");
    w.pivot(|p| {
        p.span = Some([1, 4]);
        p.rows[0].col = 0;
        p.values = vec![Measure {
            col: 1,
            how: How::Sum,
            show_as: ShowAs::Values,
        }];
    });
    w.menu(&format!("table-{}-B2", i + 1), "pivot-source-rows");
    let t = w.rt.state.project().tables.last().unwrap();
    let input = |col, row| t.sheet.input(Pos::new(col, row));
    assert_eq!(
        (input(1, 0), input(1, 1), input(1, 2)),
        ("Haus", "10", "30")
    );
    assert_eq!(t.rows, 3);
}
