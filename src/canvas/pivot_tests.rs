use super::persistence_tests::Workspace;
use super::pivot::{Every, How, Measure, Pivot};
use super::*;
use crate::engine::Value;
use serde_json::{Value as Json, json};

const ORDERS: [[&str; 4]; 8] = [
    ["Date", "Category", "Shop", "Amount"],
    ["3/1/2026", "Food", "Market", "$12.50"],
    ["3/1/2026", "Travel", "Rail", "$80"],
    ["3/2/2026", "food", "Bakery", "$4"],
    ["3/2/2026", "", "Market", "$1"],
    ["", "", "", ""],
    ["3/4/2026", "Travel", "Taxi", "$20"],
    ["Total", "", "", "=SUM(D2:D7)"],
];

const LAYOUT: [[&str; 4]; 5] = [
    ["Region", "Item", "Quarter", "Sales"],
    ["North", "A", "Q1", "10"],
    ["North", "A", "Q2", "20"],
    ["North", "B", "Q1", "30"],
    ["South", "C", "Q2", "40"],
];

const FB4_AMOUNTS: [[&str; 2]; 7] = [
    ["Item", "Amount"],
    ["A", "1"],
    ["B", "2"],
    ["C", "3"],
    ["D", "4"],
    ["E", "5"],
    ["F", "6"],
];

fn fb4_recipe(w: &Window) -> &Pivot {
    w.rt.state
        .project()
        .tables
        .last()
        .unwrap()
        .pivot
        .as_ref()
        .unwrap()
}

#[test]
fn fb4_show_custom_count_uses_keyboard_undo_and_reopening() {
    let file = Workspace::new();
    let mut w = file.open();
    w.with_table("Amounts", &FB4_AMOUNTS);
    w.act("add-pivot");
    w.rt.update(|_, tx| tx.focus("pivot-rows-0", true));
    w.press(Key::Text(" ".into()));
    assert!(
        w.rt.popup_menu()
            .unwrap()
            .find("top-custom:0:false")
            .is_some()
    );
    w.pick("top-custom:0:false");
    w.keys("3\n");
    let p = w.rt.state.project();
    let pivot = p.tables.last().unwrap();
    assert_eq!(pivot.pivot.as_ref().unwrap().rows[0].top.unwrap().count, 3);
    assert_eq!(pivot.rows, 5);
    w.shortcut('z');
    assert!(fb4_recipe(&w).rows[0].top.is_none());
    w.choose_group("pivot-rows-0", "top-custom:0:false");
    w.keys("3\n");
    w.choose_group("pivot-rows-0", "top-custom:0:true");
    w.keys("0\n");
    assert!(w.rt.state.ranging.is_some());
    assert_eq!(fb4_recipe(&w).rows[0].top.unwrap().count, 3);
    w.press(Key::Escape);
    assert!(w.rt.state.ranging.is_none());
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert_eq!(fb4_recipe(&w).rows[0].top.unwrap().count, 3);
}

#[test]
fn fb4_sort_and_show_offer_each_aggregation_once() {
    let mut w = Window::open();
    w.with_table("Amounts", &FB4_AMOUNTS);
    w.act("add-pivot");
    w.choose_group("pivot-add-values", "1");
    w.choose_group("pivot-values-0", "% of Grand Total");
    w.choose_group("pivot-add-values", "1");
    w.choose_group("pivot-values-2", "Average");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let pivot = p.tables.last_mut().unwrap().pivot.as_mut().unwrap();
        pivot.rows[0].sort.value = Some(1);
        pivot.rows[0].sort.descending = true;
        pivot.rows[0].top = Some(pivot::Top {
            value: 1,
            count: 5,
            bottom: false,
            other: false,
        });
        p.recalculate();
    });
    w.rt.click("pivot-rows-0");
    w.rt.frame(FRAME);
    let menu = w.rt.popup_menu().unwrap();
    assert!(menu.find("sort:1:true").is_none());
    assert!(menu.find("top:1:false:5").is_none());
    assert!(menu.find("sort:0:true").unwrap().is_checked());
    assert!(menu.find("sort:2:true").is_some());
    w.pick("top-custom:0:false");
    w.keys("3\n");
    assert_eq!(fb4_recipe(&w).rows[0].top.unwrap().value, 1);
    let serial = w.rt.state.history.serial;
    w.choose_group("pivot-rows-0", "top-custom:0:false");
    w.keys("3\n");
    assert_eq!(w.rt.state.history.serial, serial);
    w.choose_group("pivot-rows-0", "sort:0:false");
    assert_eq!(fb4_recipe(&w).rows[0].sort.value, Some(1));
    w.choose_group("pivot-values-0", "remove");
    assert_eq!(fb4_recipe(&w).rows[0].top.unwrap().count, 3);
    assert_eq!(w.rt.state.project().tables.last().unwrap().rows, 5);
}

#[test]
fn fb4_inspector_explains_that_the_source_filter_is_not_applied() {
    let mut w = Window::open();
    let i = w.with_table("Amounts", &FB4_AMOUNTS);
    w.go(i, 0, 1);
    w.rt.update(|s, tx| s.command("filter:0:1", tx));
    w.act("add-pivot");
    assert!(w.rt.find("pivot-source-filter-notice").is_some());
    assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, n)| {
        n.label()
            .is_some_and(|text| text.contains("Source rows hidden by a filter are included."))
    }));
    let p = w.rt.state.project();
    let j = p.tables.len() - 1;
    assert_eq!(
        p.results.value(j, Pos::new(1, p.tables[j].rows - 1)),
        Value::Num(21.0)
    );
}

#[test]
fn fb4_field_growth_pans_only_as_needed_without_moving_or_zooming() {
    for key in ["pivot-add-cols", "pivot-add-rows"] {
        let mut w = Window::open();
        let i = w.with_table("Layout", &LAYOUT);
        w.act("add-pivot");
        w.rt.frame(1.0);
        let j = i + 1;
        let room = w.rt.state.world_viewport();
        w.rt.update(|s, _| {
            let p = s.project_mut();
            let size = p.tables[j].size();
            p.tables[j]
                .position
                .set([room[0] - size[0] - 8.0, room[1] - size[1] - 8.0]);
            p.pan_to([0.0, 0.0]);
        });
        w.rt.frame(FRAME);
        let before: Vec<_> =
            w.rt.state
                .project()
                .tables
                .iter()
                .map(|t| t.position.get())
                .collect();
        let zoom = w.rt.state.project().zoom;
        w.choose_group(key, "1");
        let p = w.rt.state.project();
        let size = p.tables[j].size();
        let at = p.tables[j].position.get();
        let pan = p.pan.get();
        assert_eq!(p.zoom, zoom);
        assert_eq!(
            p.tables
                .iter()
                .map(|t| t.position.get())
                .collect::<Vec<_>>(),
            before
        );
        for axis in 0..2 {
            if size[axis] <= room[axis] {
                assert!(
                    (pan[axis] + (at[axis] + size[axis] - room[axis]).max(0.0)).abs() < 0.01,
                    "{key}: axis {axis}, size {size:?}, at {at:?}, pan {pan:?}, room {room:?}"
                );
                assert!(at[axis] + pan[axis] >= 0.0);
                assert!(at[axis] + size[axis] + pan[axis] <= room[axis] + 0.01);
            }
        }
    }
}

#[test]
fn fb4_field_growth_does_not_push_aside_a_neighbor() {
    let mut w = Window::open();
    let i = w.with_table("Amounts", &FB4_AMOUNTS);
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "top-custom:0:false");
    w.keys("3\n");
    let neighbor = w.with_table("Notes", &[["Note"], ["Keep here"]]);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let table = &p.tables[i + 1];
        let [x, y] = table.position.get();
        p.tables[neighbor]
            .position
            .set([x, y + table.size()[1] + 32.0]);
    });
    w.rt.frame(FRAME);
    let before = w.rt.state.project().tables[neighbor].position.get();
    w.go(i + 1, 0, 0);
    w.choose_group("pivot-rows-0", "top-custom:0:false");
    w.keys("4\n");
    assert_eq!(w.rt.state.project().tables[neighbor].position.get(), before);
}

#[test]
fn pivot_layout_upgrade_preserves_existing_drawing_order() {
    let file = Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.rt.frame(1.0);
    drop(w);
    let mut saved: Json = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = json!(persistence::VERSION - 1);
    saved["projects"][0]["stacking"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let expected = saved["projects"][0]["stacking"].clone();
    std::fs::write(file.path(), saved.to_string()).unwrap();
    let mut w = file.open();
    w.rt.frame(1.0);
    let now: Json = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    assert_eq!(now["projects"][0]["stacking"], expected);
}

impl Window {
    /// Adds a table in a free place and says which one it is.
    pub(super) fn with_table<const N: usize>(&mut self, name: &str, rows: &[[&str; N]]) -> usize {
        self.rt.update(|s, _| {
            let viewport = s.world_viewport();
            let p = s.project_mut();
            let mut sheet = Sheet::default();
            for (r, row) in rows.iter().enumerate() {
                for (c, input) in row.iter().enumerate() {
                    sheet.enter(Pos::new(c as u32, r as u32), input);
                }
            }
            let mut table = Table::new(name, sheet);
            (table.cols, table.rows) = (N as u32, rows.len() as u32);
            table.position.set(p.place_object(table.size(), viewport));
            p.put_tables(vec![table]).unwrap();
            p.recalculate();
            p.selected.clear();
        });
        self.rt.frame(FRAME);
        self.rt.state.project().tables.len() - 1
    }

    /// Selects a cell wherever it is.
    pub(super) fn go(&mut self, i: usize, col: u32, row: u32) {
        self.rt.update(|s, _| {
            let p = s.project_mut();
            p.selected.clear();
            (p.active, p.far, p.chart) = ((i, Pos::new(col, row)), None, None);
            s.reveal_cell(i, Pos::new(col, row));
        });
        self.rt.frame(FRAME);
    }

    /// What the last table shows, row by row.
    pub(super) fn pivoted(&self) -> Vec<Vec<String>> {
        let p = self.rt.state.project();
        let i = p.tables.len() - 1;
        let row = |row| {
            let cols = p.tables[i].visible_cols();
            cols.map(|col| p.results.display(i, Pos::new(col, row)))
                .collect()
        };
        p.tables[i].visible_rows().map(row).collect()
    }

    /// Changes what the last table shows as a pivot table.
    pub(super) fn pivot(&mut self, change: impl Fn(&mut Pivot)) {
        self.rt.update(|s, _| {
            let p = s.project_mut();
            change(p.tables.last_mut().unwrap().pivot.as_mut().unwrap());
            p.recalculate();
        });
        self.rt.frame(FRAME);
    }

    /// The rows of a summary, each with its cells in one line.
    pub(super) fn summary(&mut self, args: Json) -> Vec<String> {
        let all = self.agent("summarize_table", args).unwrap();
        let text = |cell: &Json| cell.as_str().map_or(cell.to_string(), str::to_owned);
        let rows = all["rows"].as_array().unwrap().iter();
        let row = |row: &Json| row.as_array().unwrap().iter().map(text).collect::<Vec<_>>();
        rows.map(|cells| row(cells).join(" | ")).collect()
    }

    pub(super) fn choose_group(&mut self, key: &str, choice: &str) {
        self.rt.click(key);
        self.rt.frame(FRAME);
        self.pick(choice);
    }
}

#[test]
fn fix34c_small_remainders_stay_amounts() {
    let mut w = Window::open();
    let data = json!({"name":"Remainder","rows":[["Kind","Amount"],
        ["A",1000000000000000_i64],["A",-999999999999999_i64]]});
    w.agent("create_table", data).unwrap();
    let values = ["sum", "average"].map(|how| json!({"column":"Amount","how":how}));
    let rows = w.summary(json!({"table":"Remainder","rows":["Kind"],"values":values,"plain":true}));
    assert_eq!(rows[1..], ["A | 1 | 0.5", "Grand Total | 1 | 0.5"]);
    w.go(2, 0, 1);
    w.act("add-pivot");
    w.choose_group("pivot-values-0", "Running Total");
    w.choose_group("pivot-rows-0", "remove");
    assert_eq!(w.pivoted()[1][1], "1");
}

#[test]
fn fix34c_long_decimal_cancellation_has_no_share() {
    let mut w = Window::open();
    let mut rows = vec![["Kind", "Amount"]];
    rows.extend(std::iter::repeat_n(["A", "0.01"], 1000));
    rows.push(["B", "-10"]);
    w.with_table("Cancellation", &rows);
    let values = json!([{"column":"Amount","how":"sum"},{"column":"Amount","how":"sum","show_as":"grand_total"},
        {"column":"Amount","how":"average"},{"column":"Amount","how":"average","show_as":"grand_total"}]);
    let rows =
        w.summary(json!({"table":"Cancellation","rows":["Kind"],"values":values,"plain":true}));
    assert_eq!(rows[1], "A | 10 | null | 0.01 | null");
    assert_eq!(rows[3], "Grand Total | 0 | null | 0 | null");
}

#[test]
fn pivot2_calculated_balances_refuse_unreliable_shares() {
    let mut w = Window::open();
    let data = json!({"name":"Paid","rows":[["Kind","Amount"],["Invoice",19.99],["Invoice",19.99],
        ["Partial",-1.01],["Partial",-1.01],["Balance","=-(B2+B4)"],["Balance","=-(B3+B5)"]]});
    w.agent("create_table", data).unwrap();
    let args = json!({"table":"Paid","rows":["Kind"],"values":[{"column":"Amount","how":"sum","show_as":"grand_total"}]});
    let error = w.agent("summarize_table", args).unwrap_err();
    assert!(error.contains("Show the amounts"));
    let data = json!({"name":"Sales","rows":[["Customer","Transaction","Amount"],
        ["A","Sale","=3*1.10"],["A","Refund",-3.30],["B","Sale",100]]});
    w.agent("create_table", data).unwrap();
    for mode in ["grand_total", "row_total", "column_total"] {
        let rows = w.summary(
            json!({"table":"Sales","rows":["Customer","Transaction"],"plain":true,
            "values":[{"column":"Amount","how":"sum","show_as":mode}]}),
        );
        assert!(rows[3].ends_with("| 1"));
    }
    let args = json!({"table":"Sales","rows":["Customer"],
        "values":[{"column":"Amount","how":"sum","show_as":"percent_difference"}]});
    assert!(
        w.agent("summarize_table", args)
            .unwrap_err()
            .contains("Show the amounts")
    );
}

#[test]
fn pivot2_empty_intersections_stay_empty() {
    let mut w = Window::open();
    let data = json!({"name":"Missing","rows":[["Kind","Quarter","Amount"],
        ["A","Q1",10],["B","Q2",20],["C","Q1",5]]});
    w.agent("create_table", data).unwrap();
    let mut args = json!({"table":"Missing","rows":["Kind"],"columns":["Quarter"],"plain":true,
        "values":[{"column":"Amount","how":"sum","show_as":"running_total"}]});
    let rows = w.summary(args.clone());
    assert_eq!(&rows[2..4], ["B | null | 20 | 30", "C | 15 | null | 35"]);
    w.go(w.rt.state.project().tables.len() - 1, 2, 1);
    w.keys("=1/0\n");
    args["values"][0]["show_as"] = json!("column_total");
    assert_eq!(w.summary(args)[2], "B | null | 1 | #DIV/0!");
}

#[test]
fn fix34_zero_noise_and_rank_ties_preserve_small_values() {
    let mut w = Window::open();
    let data =
        json!({"name":"Zero","rows":[["Kind","Amount"],["A",0.1],["B",0.2],["C",-0.1],["D",-0.2]]});
    w.agent("create_table", data).unwrap();
    let args = |table| {
        json!({"table":table,"rows":["Kind"],
        "values":[{"column":"Amount","how":"sum","show_as":"grand_total"}],"plain":true})
    };
    let rows = w.agent("summarize_table", args("Zero")).unwrap()["rows"].clone();
    assert!(rows[1][1].is_null() && rows[4][1].is_null());
    w.with_table("Small", &[["Kind", "Amount"], ["A", "1e-30"]]);
    let small = w.agent("summarize_table", args("Small")).unwrap();
    assert_eq!(small["rows"][1][1], json!(1));
    let data = json!({"name":"Lost","rows":[["Kind","Amount"],["A",1e16],["A",0.3333333333333333],["A",-1e16]]});
    w.agent("create_table", data).unwrap();
    let rows = w.summary(json!({"table":"Lost","rows":["Kind"],"plain":true,
        "values":[{"column":"Amount","how":"sum"}]}));
    assert_eq!(rows[1], "A | 0.3333333333333333");
    let data =
        json!({"name":"Ties","rows":[["Kind","Amount"],["A","=0.1+0.2"],["B",0.3],["C",0.2]]});
    w.agent("create_table", data).unwrap();
    let rows = w.summary(json!({"table":"Ties","rows":["Kind"],
        "values":[{"column":"Amount","how":"sum","show_as":"rank"}],"plain":true}));
    assert_eq!(rows[1..4], ["A | 1", "B | 1", "C | 3"]);
}

#[test]
fn fix34_ranks_and_date_differences_have_numeric_formats() {
    let mut w = Window::open();
    let data = json!({"name":"Formats","rows":[["Kind","Money","Percent","Date"],
        ["A","$10","10%","1/1/2026"],["B","$20","20%","1/3/2026"]]});
    w.agent("create_table", data).unwrap();
    let args = |plain| {
        json!({"table":"Formats","rows":["Kind"],"plain":plain,"values":[
        {"column":"Money","how":"sum","show_as":"rank"},
        {"column":"Percent","how":"sum","show_as":"rank"},
        {"column":"Date","how":"sum","show_as":"rank"},
        {"column":"Date","how":"sum","show_as":"difference"},
        {"column":"Date","how":"sum","show_as":"percent_difference"}]})
    };
    let rows = w.agent("summarize_table", args(true)).unwrap()["rows"].clone();
    assert_eq!(rows[1][3], json!(2));
    assert_eq!(rows[2][4], json!(2));
    let rows = w.agent("summarize_table", args(false)).unwrap()["rows"].clone();
    assert!((1..4).all(|n| rows[1][n] == json!("2")));
    assert_eq!(rows[2][4], json!("2"));
    assert!(rows[2][5].as_str().unwrap().ends_with('%'));
}

#[test]
fn fix34_column_parents_work_and_losing_a_parent_uses_grand_total() {
    let mut w = Window::open();
    let data = json!({"name":"Parents","rows":[["Region","Item","Sales"],["N","A",30],["N","B",70],["S","C",100]]});
    w.agent("create_table", data).unwrap();
    let args = json!({"table":"Parents","columns":["Region","Item"],
        "values":[{"column":"Sales","how":"sum","show_as":"parent_group"}],"plain":true});
    let reply = w.agent("summarize_table", args).unwrap();
    assert_eq!(reply["rows"][1][1], json!(0.3));
    assert_eq!(reply["rows"][1][2], json!(0.7));
    w.go(2, 0, 1);
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    w.choose_group("pivot-values-0", "% of Parent Group");
    w.choose_group("pivot-rows-1", "across");
    assert_eq!(w.pivoted()[1][1], "15.00%");
    assert!(w.pivoted()[0][1].ends_with("% of Grand Total"));
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Sales · % of Grand Total, Sum. Values"))
    );
    w.rt.click("pivot-values-0");
    w.rt.frame(FRAME);
    assert!(
        w.rt.popup_menu()
            .unwrap()
            .find("% of Parent Group")
            .is_none()
    );
    assert!(
        w.rt.popup_menu()
            .unwrap()
            .find("% of Grand Total")
            .unwrap()
            .is_checked()
    );
}

#[test]
fn comparisons_do_not_repeat_lookups_for_every_sibling() {
    let mut w = Window::open();
    let data: Vec<_> = (0..100).map(|n| n.to_string()).collect();
    let rows: Vec<_> = data.iter().map(|n| [n.as_str(), n.as_str()]).collect();
    w.with_table("Large", &[&[["Group", "Amount"]][..], &rows].concat());
    let values = ["running_total", "rank", "percent_difference"]
        .map(|mode| json!({"column":"Amount","how":"sum","show_as":mode}));
    pivot::LOOKUPS.set(0);
    w.summary(json!({"table":"Large","rows":["Group"],"values":values}));
    let lookups = pivot::LOOKUPS.get();
    assert!((400..=700).contains(&lookups), "{lookups} lookups");
    for how in ["product", "deviation", "variance", "median"] {
        pivot::CALCULATIONS.set(0);
        w.summary(json!({"table":"Large","rows":["Group"],
            "values":[{"column":"Amount","how":how,"show_as":"grand_total"}]}));
        assert_eq!(pivot::CALCULATIONS.get(), 101, "{how}");
    }
}

#[test]
fn pivot3_generated_columns_keep_identity_when_missing_sorted_and_reopened() {
    let file = Workspace::new();
    let mut w = file.open();
    let data = json!({"name":"Orders","rows":[["Item","Quarter","Sales"],["A","Q1",10],
        ["A","Q2",100],["B","Q1",20],["B","Q2",1]]});
    w.agent("create_table", data).unwrap();
    w.go(2, 0, 1);
    w.act("add-pivot");
    w.choose_group("pivot-add-cols", "1");
    let source = w.rt.state.project().tables.len() - 1;
    w.act("add-pivot");
    let target = source + 1;
    let keep = filters::Keep::Rule(rules::Test::More, vec!["50".into()]);
    w.pivot(|p| {
        p.filter.push((2, keep.clone()));
        p.rows[0].sort.value = Some(2);
        p.rows[0].sort.descending = true;
    });
    let expected = w.pivoted();
    w.go(source, 0, 1);
    w.rt.set_system_screen_reader(true);
    w.rt.update(|_, tx| tx.focus("pivot-cols-0", false));
    w.rt.frame(FRAME);
    w.keys(" ");
    w.pick("sort:0:true");
    assert_eq!(w.pivoted(), expected);
    w.choose_group("pivot-add-filter", "1");
    w.choose_group("pivot-filter-0", "is:1");
    assert_eq!(w.pivoted()[1], ["B", "20", "20"]);
    assert_eq!(w.pivoted()[2], ["A", "10", "10"]);
    w.shortcut('z');
    assert_eq!(w.pivoted(), expected);
    assert!(w.rt.accessibility_action("pivot-filter-0", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    w.pick("is:1");
    let top = serde_json::from_value(json!({"value":2,"count":1,"other":false})).unwrap();
    w.pivot(|p| p.rows[0].top = Some(top));
    assert_eq!(w.pivoted().len(), 3);
    w.pivot(|p| p.rows[0].top = None);
    w.go(target, 0, 1);
    w.rt.click("pivot-rows-0");
    w.rt.frame(FRAME);
    let menu = w.rt.popup_menu().unwrap();
    assert!(menu.find("sort:1:true").is_none());
    assert!(menu.find("sort:2:true").is_some());
    w.pick("all");
    let missing = w.pivoted();
    w.go(2, 0, 1);
    w.act("col-left");
    assert_eq!(w.pivoted(), missing);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.pivoted(), missing);
    w.go(source, 0, 1);
    w.choose_group("pivot-filter-0", "all");
    assert_eq!(w.pivoted(), expected);
    let data = [
        ["Kind", "Units", "Amount", "Amount"],
        ["A", "1", "10", "20"],
    ];
    w.with_table("Amounts", &data);
    w.act("add-pivot");
    w.act("add-pivot");
    assert_eq!(w.pivoted()[1], ["A", "1", "10", "20"]);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.pivoted()[1], ["A", "1", "10", "20"]);
    w.go(w.rt.state.project().tables.len() - 2, 0, 1);
    w.pivot(|p| p.values = vec![p.values[1]]);
    w.choose_group("pivot-values-0", "remove");
    assert_eq!(w.pivoted()[1], ["A", "10"]);
    w.choose_group("pivot-values-0", "remove");
    assert!(w.pivoted()[0][0].contains("unique source headings"));
}

#[test]
fn pivot_limits_exclude_unselected_groups() {
    let mut w = Window::open();
    let data = json!({"name":"Ranks","rows":[["Region","Customer","Sales"],
        ["Other","best",20],["Other","low",1],["A","best",10],["A","low",1],
        ["B","best",5],["B","low",2],["Other (Remaining)","best",3]]});
    w.agent("create_table", data).unwrap();
    let mut args = json!({"table":"Ranks","rows":[
        {"column":"Region","top":{"count":1}},
        {"column":"Customer","top":{"count":1,"other":false}}],
        "values":[{"column":"Sales","how":"sum"}],"plain":true});
    let rows = w.summary(args.clone());
    let expected = "Other | best | 20\nGrand Total | null | 20";
    assert_eq!(rows[1..].join("\n"), expected);
    args["rows"][0]["top"]["other"] = json!(true);
    args["filter"] = json!({"Region":{"Without":["Other"]}});
    let error = w.agent("summarize_table", args).unwrap_err();
    assert!(error.contains("Include Other"));
}

#[test]
fn pivot_filter_values_do_not_fill_rows_and_menu_uses_real_data() {
    let mut w = Window::open();
    let data = [
        ["first", "1", "first"],
        ["second", "2", "first"],
        ["", "", "excluded"],
        ["Total", "=SUM(B1:B3)", "footer"],
    ];
    let i = w.with_table("Data", &data);
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[i];
        t.sheet.header = false;
        t.freeze_row = true;
        t.footer = true;
    });
    w.act("add-pivot");
    w.pivot(|p| p.rows[0].col = 0);
    w.pivot(|p| p.filter.push((3, filters::Keep::only("Z".into()))));
    assert!(w.rt.find("pivot-filter-0").is_none());
    w.choose_group("pivot-add-filter", "2");
    assert_eq!(w.pivoted().len(), 4);
    w.rt.click("pivot-filter-1");
    w.rt.frame(FRAME);
    let menu = w.rt.popup_menu().unwrap();
    assert_eq!(menu.find("is:0").unwrap().title(), "first");
    assert!(menu.find("is:1").is_none());
    w.pick("none");
    assert_eq!(w.pivoted().len(), 2);
    w.choose_group("pivot-filter-1", "is:0");
    w.go(i, 0, 2);
    w.keys("third\t3\n");
    assert_eq!(w.pivoted().len(), 4);
    let args = json!({"table":"Data","start":"C1","rows":[["west"],["west"],["west"]]});
    w.agent("write_cells", args).unwrap();
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-filter-1", "is:0");
    w.go(i, 2, 0);
    w.keys("first\n");
    assert_eq!(w.pivoted().len(), 5);
}

#[test]
fn pivot_layout_uses_produced_measures_and_preserves_single_summary_charts() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Measures",
        &[
            ["Region", "Item", "Sales", "Cost"],
            ["North", "A", "10", "1"],
            ["North", "B", "20", "2"],
            ["South", "C", "40", "4"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "remove");
    w.choose_group("pivot-add-cols", "1");
    w.rt.click("pivot-grand-rows");
    w.rt.frame(FRAME);
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-values-1", "remove");
    assert_eq!(w.pivoted()[1], ["Grand Total", "10", "20", "40"]);
    let j = w.rt.state.project().tables.len() - 1;
    w.go(j, 1, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(3, 1)));
    w.act("add-chart-line");
    let range = w.rt.state.project().charts[0].range;
    w.go(j, 1, 1);
    for _ in 0..2 {
        w.rt.click("pivot-grand-cols");
        w.rt.frame(FRAME);
        let p = w.rt.state.project();
        assert_eq!(p.charts[0].range, range);
        assert_eq!(charts::plotted(p, j, range), [1]);
        let read = w.summary(
            json!({"table":"Measures Pivot Pivot","values":[{"column":"column:B","how":"sum"}]}),
        );
        assert_eq!(read[1], "Grand Total | 10");
    }
    w.rt.click("pivot-grand-cols");
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.rt.state.project().charts[0].range, range);
    assert_eq!(charts::plotted(w.rt.state.project(), j, range), [1]);
    w.rt.update(|s, _| s.project_mut().selected = vec![i + 1]);
    w.act("delete");
    let read = w.summary(
        json!({"table":"Measures Pivot Pivot","values":[{"column":"column:B","how":"sum"}]}),
    );
    assert_eq!(read[1], "Grand Total | 10");
}

#[test]
fn pivot_layout_missing_row_fields_remain_summary_data() {
    let mut w = Window::open();
    let i = w.with_table(
        "Groups",
        &[
            ["Region", "Sales", "Cost"],
            ["North", "10", "1"],
            ["South", "20", "2"],
        ],
    );
    w.act("add-pivot");
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "remove");
    w.choose_group("pivot-add-rows", "2");
    w.choose_group("pivot-values-1", "remove");
    w.rt.click("pivot-grand-cols");
    w.rt.frame(FRAME);
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-values-1", "remove");
    assert_eq!(w.pivoted()[1], ["", "30"]);
    let read = json!({"table":"Groups Pivot Pivot","values":[{"column":"B","how":"sum"}]});
    assert_eq!(w.summary(read.clone())[1], "Grand Total | 30");
    w.rt.update(|s, _| s.project_mut().selected = vec![i + 1]);
    w.act("delete");
    assert_eq!(w.summary(read)[1], "Grand Total | 30");
}

#[test]
fn pivot_layout_partial_chart_ranges_survive_toggles_and_undo() {
    let mut w = Window::open();
    let i = w.with_table(
        "Ranges",
        &[
            ["Region", "Quarter", "Sales"],
            ["North", "Q1", "10"],
            ["North", "Q2", "20"],
            ["South", "Q1", "40"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-cols", "1");
    w.go(i + 1, 2, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(3, 2)));
    w.act("add-chart-line");
    let range = w.rt.state.project().charts[0].range;
    w.go(i + 1, 0, 1);
    w.rt.click("pivot-grand-rows");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().charts[0].range, range);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().charts[0].range, range);
}

#[test]
fn pivot_layout_hidden_totals_keep_chart_references_and_empty_headers() {
    let mut w = Window::open();
    let i = w.with_table(
        "Totals",
        &[
            ["Region", "Quarter", "Sales"],
            ["North", "Q1", "10"],
            ["North", "Q2", "20"],
            ["South", "Q1", "40"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-cols", "1");
    w.go(i + 1, 3, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(3, 2)));
    w.act("add-chart-line");
    let range = w.rt.state.project().charts[0].range;
    w.go(i + 1, 3, 1);
    w.rt.click("pivot-grand-rows");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(p.charts[0].range, range);
    assert!(charts::plotted(p, i + 1, range).is_empty());
    assert!(p.tables[i + 1].visible(p.active.1));
    w.act("show-cols");
    assert_eq!(w.pivoted()[0].len(), 4);
    w.rt.click("pivot-grand-rows");
    w.rt.frame(FRAME);
    let key = format!("table-{}-hidden-column-3", i + 1);
    w.rt.update(|s, _| s.resizing = Some(i + 1));
    assert!(w.rt.accessibility_action(&key, rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(w.pivoted()[0].len(), 3);
    w.rt.update(|s, _| s.resizing = None);
    assert!(w.rt.accessibility_action(&key, rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(w.pivoted()[0].len(), 4);
    w.rt.click("pivot-grand-rows");
    w.rt.frame(FRAME);
    w.rt.click("pivot-grand-rows");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().charts[0].range, range);
    assert_eq!(charts::plotted(w.rt.state.project(), i + 1, range), [1, 2]);
    w.with_table("Empty", &[["Kind", "Amount"], ["A", "1"]]);
    w.act("add-pivot");
    w.rt.click("pivot-grand-cols");
    w.rt.frame(FRAME);
    w.choose_group("pivot-add-filter", "0");
    w.choose_group("pivot-filter-0", "none");
    assert_eq!(w.pivoted().len(), 1);
    let result = w
        .agent(
            "summarize_table",
            json!({"table":"Empty Pivot",
        "values":[{"column":"B","how":"count"}],"plain":true}),
        )
        .unwrap();
    assert!(result["rows"][1][1].is_null());
}

#[test]
fn pivot_layout_divider_click_keeps_automatic_widths_and_redo() {
    let mut w = Window::open();
    let i = w.with_table(
        "Widths",
        &[["Customer Category Description", "Amount"], ["A", "1"]],
    );
    w.act("add-pivot");
    w.go(i, 1, 1);
    w.keys("2\n");
    w.shortcut('z');
    w.go(i + 1, 0, 1);
    w.act("fit-columns");
    assert!(
        w.rt.state.project().tables[i + 1]
            .pivot
            .as_ref()
            .unwrap()
            .auto_widths
            .contains_key(&0)
    );
    w.rt.click(&format!("table-{}-resize-col-0", i + 1));
    w.rt.frame(FRAME);
    assert!(
        w.rt.state.project().tables[i + 1]
            .pivot
            .as_ref()
            .unwrap()
            .auto_widths
            .contains_key(&0)
    );
    w.act("redo");
    assert_eq!(w.pivoted()[1], ["A", "2"]);
}

#[test]
fn pivot_layout_menus_survive_data_edits_and_controls_wait_for_a_drag() {
    let mut w = Window::open();
    let i = w.with_table("Sales", &LAYOUT);
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    w.rt.click("pivot-values-0");
    w.rt.frame(FRAME);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[i].sheet.enter(Pos::new(3, 1), "1e20");
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.pick("% of Grand Total");
    assert!(w.pivoted()[0][2].contains("% of Grand Total"));
    w.rt.update(|s, _| s.resizing = Some(i + 1));
    assert!(w.rt.accessibility_action("pivot-zero", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    assert!(
        !w.rt.state.project().tables[i + 1]
            .pivot
            .as_ref()
            .unwrap()
            .layout
            .zero
    );
    w.rt.update(|s, _| s.resizing = None);
    assert!(w.rt.accessibility_action("pivot-zero", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    assert!(
        w.rt.state.project().tables[i + 1]
            .pivot
            .as_ref()
            .unwrap()
            .layout
            .zero
    );
}

#[test]
fn pivot_layout_totals_repeat_names_and_zero_use_real_summaries() {
    let mut w = Window::open();
    w.with_table("Sales", &LAYOUT);
    let args = json!({"table":"Sales","rows":["Region","Item"],"columns":["Quarter"],
        "values":[{"column":"Sales","how":"sum"}]});
    for grand in [[false, true], [true, false], [false, false], [true, true]] {
        let mut a = args.clone();
        a["layout"] = json!({"grand_totals":grand});
        let rows = w.summary(a);
        assert_eq!(rows.len(), 4 + usize::from(grand[1]));
        assert_eq!(rows[0].ends_with("Grand Total"), grand[0]);
        assert_eq!(rows.last().unwrap().starts_with("Grand Total"), grand[1]);
    }
    let mut a = args.clone();
    a["layout"] = json!({"repeat_names":true,"zero":true});
    let rows = w.summary(a);
    assert_eq!(rows[2], "North | B | 30 | 0 | 30");
    assert_eq!(rows[3], "South | C | 0 | 40 | 40");
    let running = json!({"table":"Sales","values":[{"column":"Sales","how":"sum","show_as":"running_total"}]});
    assert_eq!(w.summary(running)[1], "Grand Total | 100");
    let plain = json!({"table":"Sales","values":[{"column":"Sales","how":"sum"}],"layout":{"grand_totals":[false,false]}});
    assert_eq!(w.summary(plain)[1], " | 100");
}

#[test]
fn pivot_layout_follows_edits_undo_voiceover_and_reopening() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table("Sales", &LAYOUT);
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    w.choose_group("pivot-add-cols", "2");
    w.rt.set_system_screen_reader(true);
    w.rt.update(|_, tx| tx.focus("pivot-grand-rows", false));
    w.rt.frame(FRAME);
    w.keys(" ");
    assert_eq!(w.pivoted()[0].len(), 4);
    w.shortcut('z');
    assert_eq!(w.pivoted()[0].len(), 5);
    for key in ["pivot-repeat", "pivot-zero", "pivot-grand-rows"] {
        w.rt.click(key);
        w.rt.frame(FRAME);
    }
    w.go(i, 3, 1);
    w.keys("50\n");
    assert_eq!(w.pivoted()[2], ["North", "B", "30", "0"]);
    w.go(i + 1, 0, 1);
    w.act("add-chart");
    let plotted = |w: &Window| {
        let p = w.rt.state.project();
        charts::plotted(p, i + 1, p.charts.last().unwrap().range)
    };
    assert_eq!(plotted(&w), [1, 2, 3]);
    let read = json!({"table":"Sales Pivot","values":[{"column":"C","how":"sum"}],"plain":true});
    assert_eq!(
        w.agent("summarize_table", read).unwrap()["rows"][1][1],
        json!(80)
    );
    w.go(i, 3, 2);
    w.keys("25\n");
    assert_eq!(w.pivoted()[1], ["North", "A", "50", "25"]);
    assert_eq!(plotted(&w), [1, 2, 3]);
    w.go(i + 1, 0, 1);
    let changed = w.pivoted();
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().pivoted(), changed);
    let mut saved: Json = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = json!(persistence::VERSION - 1);
    saved["projects"][0]["tables"][i + 1]
        .as_object_mut()
        .unwrap()
        .remove("grouped");
    let pivot = saved["projects"][0]["tables"][i + 1]["pivot"]
        .as_object_mut()
        .unwrap();
    for key in ["layout", "auto_widths"] {
        pivot.remove(key);
    }
    std::fs::write(file.path(), saved.to_string()).unwrap();
    let old = file.open().pivoted();
    assert_eq!(old[2], ["", "B", "30", "", "30"]);
    assert_eq!(old.last().unwrap(), &["Grand Total", "", "80", "65", "145"]);
}

#[test]
fn pivot_layout_empty_date_measures_are_numeric_zero() {
    let mut w = Window::open();
    w.with_table(
        "Dates",
        &[
            ["Region", "Quarter", "Date"],
            ["North", "Q1", "3/1/2026"],
            ["South", "Q2", "3/2/2026"],
        ],
    );
    let result = w
        .agent(
            "summarize_table",
            json!({"table":"Dates","rows":["Region"],
        "columns":["Quarter"],"values":[{"column":"Date","how":"min"}],
        "layout":{"zero":true},"plain":true}),
        )
        .unwrap();
    assert_eq!(result["rows"][1][1], json!("2026-03-01"));
    assert_eq!(result["rows"][1][2], json!(0));
}

#[test]
fn pivot_widths_fit_new_labels_but_keep_the_persons_width_after_reopening() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Dates",
        &[
            ["Date", "Amount"],
            ["12/31/2025", "1"],
            ["1/1/2026", "2"],
            ["1/4/2026", "3"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "Week");
    let fits = |w: &Window| {
        let p = w.rt.state.project();
        assert!(p.tables[i + 1].sheet.width(0) + 0.5 >= p.fitted_width(i + 1, 0));
    };
    fits(&w);
    w.go(i, 0, 0);
    w.keys("Date of the Most Recent Customer Contact and Follow-Up\n");
    fits(&w);
    assert!(w.rt.state.project().tables[i + 1].sheet.width(0) > 260.0);
    w.go(i + 1, 0, 1);
    let at = w.at(&format!("table-{}-resize-col-0", i + 1));
    w.drag(at, (at.0 + 42.0, at.1));
    let width = w.rt.state.project().tables[i + 1].sheet.width(0);
    w.go(i, 0, 0);
    w.keys("A Much Longer Date Heading That the Person Wants to Keep Narrow\n");
    assert_eq!(w.rt.state.project().tables[i + 1].sheet.width(0), width);
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(
        file.open().rt.state.project().tables[i + 1].sheet.width(0),
        width
    );
}

#[test]
fn pivot_sort_top_and_other_keep_ties_and_aggregate_the_source() {
    let mut w = Window::open();
    let kinds = "Kind A B C D E F G H I J K L".split_whitespace();
    let amounts = "Amount 1 =8+0.1+0.2-0.3 8 2 3 4 5 6 7 9 10 11".split_whitespace();
    let rows: Vec<_> = kinds.zip(amounts).map(|(k, a)| [k, a]).collect();
    w.with_table("Sales", &rows);
    let values = json!([{"column":"Amount","how":"sum"},{"column":"Amount","how":"unique"}]);
    for (count, bottom, total) in [(5, false, 46), (10, false, 71), (10, true, 53)] {
        let rows = w.summary(json!({"table":"Sales",
            "rows":[{"column":"Kind","sort":{"value":0,"descending":true},
                "top":{"value":0,"count":count,"bottom":bottom,"other":false}}],
            "values":values}));
        assert_eq!(rows.len(), count + 2);
        let grand = rows.last().unwrap();
        assert!(grand.starts_with(&format!("Grand Total | {total} |")));
        if count == 5 && !bottom {
            assert_eq!(&rows[4..=5], ["B | 8 | 1", "C | 8 | 1"]);
        }
    }
    let rows = w.summary(json!({"table":"Sales",
        "columns":[{"column":"Kind","sort":{"value":0,"descending":true},
            "top":{"value":0,"count":2}}],
        "values":[{"column":"Amount","how":"sum"}]}));
    assert_eq!(rows[0], " | L | K | Grand Total");
    assert_eq!(rows[1], "Grand Total | 11 | 10 | 21");
    let rows = w.summary(json!({"table":"Sales",
        "rows":["Kind"],"values":[{"column":"Amount","how":"sum"}],
        "filter":{"Amount":{"Rule":["More",["8"]]}}}));
    assert_eq!(rows[4], "Grand Total | 30");
    w.with_table("Dates", &ORDERS);
    let dates = json!({"table":"Dates","values":[{"column":"Amount","how":"sum"}],"filter":{"Date":{"Rule":["Less",["3/2/2026"]]}}});
    assert_eq!(w.summary(dates)[1], "Grand Total | $92.50");
    let args =
        json!({"table":"Sales","rows":[{"column":"Kind","top":{"count":0}}],"values":values});
    assert!(w.agent("summarize_table", args).is_err());
    for values in [json!([]), json!(["ten"])] {
        let args = json!({"table":"Revenue","values":[{"column":"Sales","how":"sum"}],
            "filter":{"Sales":{"Rule":["More",values]}}});
        let error = w.agent("summarize_table", args).unwrap_err();
        assert!(error.contains("Sales") && (error.contains("compare") || error.contains("number")));
    }
}

#[test]
fn show_as_shares_running_totals_differences_and_ranks_use_sibling_groups() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Sales",
        &[
            ["Region", "Item", "Sales"],
            ["North", "A", "$30"],
            ["North", "B", "$70"],
            ["South", "C", "$100"],
        ],
    );
    let modes = "values grand_total row_total column_total parent_group running_total \
        difference percent_difference rank";
    let values: Vec<_> = modes
        .split_whitespace()
        .map(|mode| json!({"column": "Sales", "how": "sum", "show_as": mode}))
        .collect();
    let rows =
        w.summary(json!({"table":"Sales","rows":["Region","Item"],"values":values,"plain":true}));
    assert_eq!(
        &rows[1..5],
        [
            "North | A | 30 | 0.15 | 1 | 0.15 | 0.3 | 30 | null | null | 2",
            "null | B | 70 | 0.35 | 1 | 0.35 | 0.7 | 100 | 40 | 1.3333333333333333 | 1",
            "South | C | 100 | 0.5 | 1 | 0.5 | 1 | 100 | null | null | 1",
            "Grand Total | null | 200 | 1 | 1 | 1 | 1 | 200 | null | null | null",
        ]
    );
    let average = w.summary(json!({"table": "Sales", "rows": ["Region"],
        "values": [{"column": "Sales", "how": "average", "show_as": "grand_total"}],
        "plain": true}));
    assert_eq!(average[1], "North | 0.75");
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    for (n, mode) in [
        "% of Grand Total",
        "% of Row Total",
        "% of Column Total",
        "% of Parent Group",
        "Running Total",
        "Difference from Previous",
        "% Difference from Previous",
        "Rank",
    ]
    .into_iter()
    .enumerate()
    {
        w.choose_group("pivot-add-values", "2");
        w.choose_group(&format!("pivot-values-{}", n + 1), mode);
    }
    w.go(i, 2, 1);
    w.keys("60\n");
    assert_eq!(
        w.pivoted()[2],
        [
            "", "B", "$70.00", "30.43%", "100.00%", "30.43%", "53.85%", "$130.00", "$10.00",
            "16.67%", "1",
        ]
    );
    let changed = w.pivoted();
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().pivoted(), changed);
}

#[test]
fn show_as_uses_row_and_column_totals_and_handles_blanks_zero_and_ties() {
    let mut w = Window::open();
    w.with_table(
        "Sales",
        &[
            ["Item", "Quarter", "Sales"],
            ["A", "Q1", "10"],
            ["A", "Q2", "20"],
            ["B", "Q1", "30"],
            ["B", "Q2", "40"],
            ["C", "Q1", "50"],
            ["C", "Q2", "50"],
        ],
    );
    let mut summary = |mode: &str, rows: Json| {
        w.agent(
            "summarize_table",
            json!({
                "table": "Sales", "rows": rows, "columns": ["Quarter"], "plain": true,
                "values": [{"column": "Sales", "how": "sum", "show_as": mode}],
            }),
        )
        .unwrap()["rows"]
            .clone()
    };
    let rows = json!(["Item"]);
    assert_eq!(
        summary("grand_total", rows.clone())[1],
        json!(["A", 0.05, 0.1, 0.15])
    );
    assert_eq!(
        summary("row_total", rows.clone())[1],
        json!(["A", 1.0 / 3.0, 2.0 / 3.0, 1])
    );
    assert_eq!(
        summary("column_total", rows.clone())[1],
        json!(["A", 1.0 / 9.0, 2.0 / 11.0, 0.15])
    );
    assert_eq!(
        summary("running_total", rows.clone())[3],
        json!(["C", 90, 110, 200])
    );
    assert_eq!(
        summary("running_total", rows.clone())[4],
        json!(["Grand Total", 90, 110, 200])
    );
    assert_eq!(
        summary("difference", rows.clone())[2],
        json!(["B", 20, 20, null])
    );
    assert_eq!(
        summary("percent_difference", rows.clone())[2],
        json!(["B", 2, 1, null])
    );
    assert_eq!(summary("rank", rows.clone())[1], json!(["A", 3, 3, null]));
    assert_eq!(
        summary("rank", rows)[4],
        json!(["Grand Total", null, null, null])
    );
    assert_eq!(
        summary("running_total", json!([]))[1],
        json!(["Grand Total", 90, 200, 200])
    );
    assert_eq!(
        summary("difference", json!([]))[1],
        json!(["Grand Total", null, 20, null])
    );
    w.with_table(
        "Zero",
        &[["Kind", "Sales"], ["A", "0"], ["B", "0"], ["C", ""]],
    );
    let reply = w
        .agent(
            "summarize_table",
            json!({"table": "Zero", "rows": ["Kind"],
        "values": [{"column": "Sales", "how": "sum", "show_as": "grand_total"},
                   {"column": "Sales", "how": "sum", "show_as": "percent_difference"},
                   {"column": "Sales", "how": "sum", "show_as": "rank"}], "plain": true}),
        )
        .unwrap();
    assert_eq!(reply["rows"][2], json!(["B", null, null, 1]));
    assert_eq!(reply["rows"][3], json!(["C", null, null, null]));
}

#[test]
fn show_as_follows_edits_undo_keyboard_voiceover_and_reopening() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table("Sales", &[["Kind", "Sales"], ["A", "$25"], ["B", "$75"]]);
    w.act("add-pivot");
    w.choose_group("pivot-add-values", "1");
    let original = w.pivoted();
    w.rt.set_system_screen_reader(true);
    w.rt.update(|_, tx| tx.focus("pivot-values-1", false));
    w.rt.frame(FRAME);
    w.keys(" ");
    w.pick("% of Grand Total");
    assert_eq!(
        w.pivoted()[0],
        ["Kind", "Sales (Sum)", "Sum of Sales, % of Grand Total"]
    );
    assert_eq!(w.pivoted()[1], ["A", "$25.00", "25.00%"]);
    assert_eq!(w.pivoted()[3], ["Grand Total", "$100.00", "100.00%"]);
    w.shortcut('z');
    assert_eq!(w.pivoted(), original);
    assert!(w.rt.accessibility_action("pivot-values-1", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    w.pick("% of Grand Total");
    w.act("add-chart");
    w.go(i, 1, 2);
    w.keys("25\n");
    assert_eq!(w.pivoted()[1], ["A", "$25.00", "50.00%"]);
    assert_eq!(w.rt.state.project().charts.last().unwrap().range.max.row, 2);
    let changed = w.pivoted();
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().pivoted(), changed);
    let mut saved: Json = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = json!(persistence::VERSION - 1);
    let measures = &mut saved["projects"][0]["tables"][i + 1]["pivot"]["values"];
    for measure in measures.as_array_mut().unwrap() {
        measure.as_object_mut().unwrap().remove("show_as");
    }
    let pivot = &mut saved["projects"][0]["tables"][i + 1]["pivot"];
    pivot.as_object_mut().unwrap().remove("filter");
    pivot.as_object_mut().unwrap().remove("heads");
    let group = pivot["rows"][0].as_object_mut().unwrap();
    group.remove("sort");
    group.remove("top");
    std::fs::write(file.path(), saved.to_string()).unwrap();
    assert_eq!(file.open().pivoted()[1], ["A", "$25.00", "$25.00"]);
}

#[test]
fn monthly_groups_follow_edits_undo_and_reopening() {
    let file = Workspace::new();
    let mut w = file.open();
    let mut data = vec![["Date".to_owned(), "Amount".to_owned()]];
    for month in (0..14).rev() {
        for (day, amount) in [(1, "5"), (2, "7")] {
            let date = format!("{}/{day}/{}", month % 12 + 1, 2025 + month / 12);
            data.push([date, amount.into()]);
        }
    }
    let rows: Vec<_> = data.iter().map(|[d, a]| [d.as_str(), a.as_str()]).collect();
    let source = w.with_table("Orders", &rows);
    w.act("add-pivot");
    let fields = w.rt.state.project().group_source(source + 1).unwrap();
    assert!(!fields.choices(0).contains(&Every::Hour));
    let monthly = w.pivoted();
    assert_eq!(monthly.len(), 16);
    assert_eq!(monthly[1], ["January 2025", "12"]);
    assert_eq!(monthly[14], ["February 2026", "12"]);
    assert!(monthly[1..15].iter().all(|r| r[1] == "12"));
    w.act("add-chart");
    w.go(1, 1, 1);
    w.keys("='Orders Pivot'::B2\n");
    w.go(source, 0, 1);
    w.keys("1/3/2025\n");
    assert_eq!(w.pivoted()[1], ["January 2025", "17"]);
    assert_eq!(w.pivoted()[14], ["February 2026", "7"]);
    assert_eq!(w.rt.state.project().results.value(1, B2), Value::Num(17.0));
    w.go(source + 1, 0, 1);
    w.rt.set_system_screen_reader(true);
    w.rt.update(|_, tx| tx.focus("pivot-add-rows", false));
    w.rt.frame(FRAME);
    w.press(Key::Tab);
    let tree = w.rt.accessibility_tree();
    let focused = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
    assert_eq!(focused.1.label(), Some("Date, Month. Rows"));
    w.keys(" ");
    w.pick("Year");
    assert_eq!(w.pivoted()[1], ["2025", "149"]);
    assert_eq!(w.rt.state.project().charts[0].range.max.row, 2);
    assert!(w.rt.accessibility_action("pivot-add-rows", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    w.pick("0");
    assert_eq!(w.pivoted()[1], ["2025", "January 2025", "17"]);
    w.shortcut('z');
    assert_eq!(w.pivoted()[1], ["2025", "149"]);
    w.shortcut('z');
    let monthly = w.pivoted();
    assert_eq!(monthly.len(), 16);
    let args = json!({"table": "Orders", "by": [{"column": "Date", "every": "month"}],
        "values": [{"column": "Amount", "how": "sum"}]});
    let reply = w.agent("summarize_table", args).unwrap();
    assert_eq!(reply["rows"], json!(monthly));
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().pivoted(), monthly);
    let mut saved: Json = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = json!(persistence::VERSION - 1);
    let group = &mut saved["projects"][0]["tables"][source + 1]["pivot"]["rows"][0];
    group.as_object_mut().unwrap().remove("every");
    std::fs::write(file.path(), saved.to_string()).unwrap();
    let w = file.open();
    assert_eq!(w.pivoted().len(), 30);
    assert_eq!(w.pivoted()[1], ["Jan 1, 2025", "5"]);
}

#[test]
fn number_ranges_have_exclusive_upper_borders_and_keep_other_values() {
    let file = Workspace::new();
    let mut w = file.open();
    let sizes = ["Size", "9.99", "10", "-0.5", "0.3", "word", "", "=1/0"];
    let amounts = ["Amount", "1", "2", "3", "4", "5", "6", "7"];
    let mut rows: Vec<_> = sizes.iter().zip(amounts).map(|(s, a)| [*s, a]).collect();
    rows.extend([["-0", "0"], ["-1e-20", "1"]]);
    let i = w.with_table("Sizes", &rows);
    w.act("add-pivot");
    let source = w.rt.state.project().group_source(i + 1).unwrap();
    assert_eq!(source.choices(0), [Every::Unique, Every::Range(10.0)]);
    let original = w.pivoted();
    w.choose_group("pivot-rows-0", "Group Numbers by Range");
    w.keys("0\n");
    assert_eq!(w.pivoted(), original);
    w.choose("shortcuts");
    w.press(Key::Escape);
    assert!(w.rt.state.ranging.is_some());
    w.shortcut('a');
    w.keys("10\n");
    let ranged = w.pivoted();
    let lines: Vec<_> = ranged[1..].iter().map(|r| r.join("|")).collect();
    let expected = "-10–0|4;0–10|5;10–20|2;word|5;#DIV/0!|7;(blank)|6;Grand Total|29";
    assert_eq!(lines.join(";"), expected);
    let args = |size| {
        json!({"table": "Sizes", "rows": [{"column": "Size", "every": size}],
        "values": [{"column": "Amount", "how": "sum"}]})
    };
    let reply = w.agent("summarize_table", args(10.0)).unwrap();
    assert_eq!(reply["rows"], json!(ranged));
    assert!(w.summary(args(0.1)).contains(&"0.3–0.4 | 4".into()));
    assert!(w.summary(args(0.5)).contains(&"9.5–10 | 1".into()));
    let error = w.agent("summarize_table", args(-1.0)).unwrap_err();
    assert!(error.contains("greater than zero"));
    w.shortcut('z');
    assert_eq!(w.pivoted(), original);
    w.choose_group("pivot-rows-0", "Group Numbers by Range");
    w.keys("10\n");
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().pivoted(), ranged);
}

#[test]
fn date_periods_use_calendar_order_and_new_fields_choose_a_useful_span() {
    let mut w = Window::open();
    let dates = [
        "Date",
        "12/31/2025 23:30",
        "1/1/2026 0:15",
        "1/1/2026 0:45",
        "1/4/2026 1:00",
    ];
    let amounts = ["Amount", "2", "3", "5", "7"];
    let rows: Vec<_> = dates.iter().zip(amounts).map(|(d, a)| [*d, a]).collect();
    w.with_table("Moments", &rows);
    for (every, first, amount, groups) in [
        ("unique", "Dec 31, 2025 11:30 PM", 2, 4),
        ("day", "Dec 31, 2025", 2, 3),
        ("week", "Week of December 28, 2025", 10, 2),
        ("month", "December 2025", 2, 2),
        ("quarter", "Q4 2025", 2, 2),
        ("year", "2025", 2, 2),
        ("weekday", "Sunday", 7, 3),
        ("hour", "Dec 31, 2025 11 PM", 2, 3),
    ] {
        let rows = w.summary(
            json!({"table": "Moments", "by": [{"column": "Date", "every": every}],
            "values": [{"column": "Amount", "how": "sum"}]}),
        );
        assert_eq!(rows[1], format!("{first} | {amount}"), "{every}");
        assert_eq!(rows.len(), groups + 2, "{every}");
        assert_eq!(rows.last().unwrap(), "Grand Total | 17");
    }
    w.act("add-pivot");
    let p = w.rt.state.project();
    let fields = p.group_source(p.tables.len() - 1).unwrap();
    assert!(fields.choices(0).contains(&Every::Hour));
    assert_eq!(w.pivoted()[2], ["Jan 1, 2026", "8"]);
    w.choose_group("pivot-add-cols", "0");
    assert_eq!(w.pivoted()[0][2], "Jan 1, 2026");
    let years = [["Date", "Amount"], ["1/1/23", "2"], ["1/1/25 1:00", "8"]];
    w.with_table("Years", &years);
    w.act("add-pivot");
    assert_eq!(w.pivoted()[1], ["2023", "2"]);
}

#[test]
fn grouping_borders_follow_floor_without_merging_large_buckets() {
    let mut w = Window::open();
    let sum = format!("=SUM({})", ["0.1"; 60].join(","));
    w.with_table("Borders", &[["N"], ["6"], [&sum], ["-1e-20"]]);
    let args = |table, size| json!({"table": table, "by": [{"column": "N", "every": size}]});
    assert_eq!(w.summary(args("Borders", 0.1)), ["N", "-0.1–0", "6–6.1"]);
    let large = [["N"], ["2000000000000001"], ["2000000000000002"]];
    w.with_table("Large", &large);
    let rows = w.summary(args("Large", 2.0));
    assert!(rows[1].starts_with("2000000000000000–"));
    assert!(rows[2].starts_with("2000000000000002–"));
    let data = json!({"name": "Decimals", "rows": [["N"], [1000000.19], [1000000.2], [150000.01], [150000.02]]});
    w.agent("create_table", data).unwrap();
    let rows = w.summary(args("Decimals", 0.1));
    let names = rows[2..].join("|");
    assert_eq!(names, "1000000.1–1000000.2|1000000.2–1000000.3");
    let rows = w.summary(args("Decimals", 0.01));
    let names = rows[1..3].join("|");
    assert_eq!(names, "150000.01–150000.02|150000.02–150000.03");
}

#[test]
fn grouping_row_fields_are_chart_names_and_keep_clipboard_identity() {
    let mut w = Window::open();
    let source = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    w.pivot(|p| p.rows[0].col = 0);
    w.choose_group("pivot-rows-0", "Month");
    w.choose_group("pivot-add-rows", "0");
    w.choose_group("pivot-rows-1", "Unique Dates");
    w.act("add-chart");
    w.rt.click("chart-type-pie");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-series-1").is_none());
    assert!(w.rt.find("chart-series-2").is_some());
    w.go(source + 1, 0, 1);
    w.choose_group("pivot-rows-0", "Year");
    w.choose_group("pivot-rows-1", "Month");
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    let shown = w.pivoted();
    w.shortcut('c');
    w.go(source, 0, 1);
    w.act("col-left");
    w.rt.update(|s, _| s.project_mut().selected = vec![source + 2]);
    w.shortcut('v');
    assert!(w.rt.state.project().tables.last().unwrap().pivot.is_some());
    assert_eq!(w.pivoted(), shown);
    w.pivot(|p| p.rows[1].col = 99);
    w.act("add-chart");
    w.rt.click("chart-type-pie");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-series-1").is_some());
}

#[test]
fn grouping_range_drafts_keep_typing_undo_and_end_on_focus_finish_or_field_changes() {
    let mut w = Window::open();
    w.with_table("Numbers", &[["A", "B"], ["9", "2"], ["10", "3"]]);
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    w.choose_group("pivot-rows-0", "Group Numbers by Range");
    w.keys("100");
    w.rt.update(|_, tx| tx.focus("canvas-search", false));
    w.rt.frame(FRAME);
    assert!(w.rt.state.ranging.is_none());
    w.choose_group("pivot-rows-0", "Group Numbers by Range");
    w.rt.update(|s, tx| s.finish(true, tx));
    assert!(w.rt.state.ranging.is_none());
    w.choose_group("pivot-rows-0", "Group Numbers by Range");
    w.act("undo");
    assert!(w.rt.state.ranging.is_some());
    w.press(Key::Escape);
    w.choose_group("pivot-rows-0", "Group Numbers by Range");
    w.pivot(|p| p.rows.swap(0, 1));
    assert!(w.rt.state.ranging.is_none() && w.rt.find("pivot-range").is_none());
    w.choose_group("pivot-rows-0", "Group Numbers by Range");
    w.pivot(|p| p.rows.clear());
    assert!(w.rt.state.ranging.is_none());
}

#[test]
fn sidebar_object_clicks_do_not_commit_an_unconfirmed_pivot_range() {
    let mut w = Window::open();
    w.with_table("Numbers", &[["A", "B"], ["1", "2"], ["2", "3"]]);
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    w.act("add-chart");
    let i = w.rt.state.project().tables.len() - 1;
    w.rt.click(&format!("jump-table-{i}"));
    w.rt.frame(FRAME);
    let before = w.pivoted();
    w.choose_group("pivot-rows-0", "Group Numbers by Range");
    let key = format!("jump-chart-{}", w.rt.state.project().charts[0].id);
    w.rt.click(&key);
    w.rt.frame(FRAME);
    assert!(w.rt.state.ranging.is_none());
    assert_eq!(w.pivoted(), before);
}

#[test]
fn canvas_order_click_cancels_group_range_and_drag_preserves_it() {
    let mut w = Window::open();
    w.with_table("Numbers", &[["A", "B"], ["1", "2"], ["2", "3"]]);
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    w.menu("project-0", "duplicate");
    let source = w.rt.state.project().id;
    let before = w.pivoted();
    w.choose_group("pivot-rows-0", "Group Numbers by Range");
    let from = w.at(&format!("canvas-open-{source}"));
    let to = w.at("project-0");
    w.rt.pointer_down(from.0, from.1);
    w.rt.pointer_move(to.0, to.1 - 18.0);
    w.rt.frame(FRAME);
    w.press(Key::Escape);
    w.rt.pointer_up(to.0, to.1 - 18.0);
    w.rt.frame(FRAME);
    assert!(w.rt.state.ranging.is_some());
    w.rt.click("project-0");
    assert!(w.rt.state.ranging.is_none());
    w.rt.click(&format!("canvas-open-{source}"));
    assert_eq!(w.pivoted(), before);
}

#[test]
fn grouping_times_and_durations_are_not_calendar_dates() {
    let mut w = Window::open();
    let source = w.with_table("Clock", &[["Time"], ["09:00"], ["17:00"]]);
    w.act("add-pivot");
    assert_eq!(w.pivoted().len(), 4);
    let args = json!({"table": "Clock", "by": [{"column": "Time", "every": "hour"}]});
    assert_eq!(w.summary(args), ["Time", "9 AM", "5 PM"]);
    w.choose_group("pivot-rows-0", "Hour");
    w.go(source, 0, 1);
    w.keys("=1e309\n");
    assert_eq!(w.pivoted()[2][0], "#NUM!");
    w.with_table("Elapsed", &[["Time"], ["26:00"]]);
    w.act("add-pivot");
    assert_eq!(w.pivoted()[1][0], "26:00");
}

#[test]
fn grouping_numbers_can_have_two_range_sizes_in_rows() {
    let mut w = Window::open();
    w.with_table("Numbers", &[["N", "Amount"], ["99", "2"], ["100", "3"]]);
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "Group Numbers by Range");
    w.keys("100\n");
    w.rt.click("pivot-add-rows");
    w.rt.frame(FRAME);
    assert!(w.rt.popup_menu().unwrap().find("0").is_some());
    w.pick("0");
    w.choose_group("pivot-rows-1", "Group Numbers by Range");
    w.keys("10\n");
    assert_eq!(w.pivoted()[1], ["0–100", "90–100", "2"]);
}

#[test]
fn grouping_agent_rejects_rows_and_by_together_clearly() {
    let mut w = Window::open();
    let args = json!({"table": "Revenue", "rows": [], "by": []});
    let error = w.agent("summarize_table", args).unwrap_err();
    assert_eq!(error, "Use either “rows” or “by”, not both.");
}

#[test]
fn address_text_functions_do_not_make_a_pivot_value_cycle() {
    let mut w = Window::open();
    let i = w.with_table(
        "Sales",
        &[
            ["Kind", "Group", "Pointer", "Amount"],
            ["a", "=FORMULATEXT(C2)", "=1", "1"],
        ],
    );
    w.go(i, 1, 1);
    w.rt.update(|s, tx| s.act("add-pivot", tx));
    w.pivot(|p| {
        p.rows[0].col = 1;
        p.values = vec![Measure {
            col: 3,
            how: How::Sum,
            show_as: pivot::ShowAs::Values,
        }];
    });
    w.go(i, 2, 1);
    w.keys("='Sales Pivot'::B2\n");
    assert!(!w.rt.state.project().tables.last().unwrap().failed);
    let p = w.rt.state.project();
    assert_eq!(
        p.results.value(p.tables.len() - 1, B2),
        crate::engine::Value::Num(1.0)
    );
    w.go(i, 1, 1);
    w.keys("=FORMULATEXT(LET(r,C2,r))\n");
    assert!(!w.rt.state.project().tables.last().unwrap().failed);
}

#[test]
fn dynamic_references_clear_obsolete_pivot_cycles_after_upstream_changes() {
    let mut w = Window::open();
    let gate = w.with_table("Gate", &[["Kind", "Value"], ["a", "1"]]);
    w.go(gate, 1, 1);
    w.rt.update(|s, tx| s.act("add-pivot", tx));
    let sales = w.with_table("Sales", &[["Kind", "Cost"], ["a", "1"]]);
    w.go(sales, 1, 1);
    w.rt.update(|s, tx| s.act("add-pivot", tx));
    let pivot = w.rt.state.project().tables.len() - 1;
    w.go(sales, 1, 1);
    w.keys("=IF('Gate Pivot'::B2=1,INDIRECT(\"'Sales Pivot'::B2\"),7)\n");
    assert!(w.rt.state.project().tables[pivot].failed);
    w.go(gate, 1, 1);
    w.keys("2\n");
    assert!(!w.rt.state.project().tables[pivot].failed);
    assert_eq!(
        w.rt.state.project().results.value(pivot, B2),
        crate::engine::Value::Num(7.0)
    );
}

#[test]
fn dynamic_references_find_growing_pivot_cycles_and_keep_error_placeholders() {
    for formula in [
        "=INDIRECT(\"'Sales Pivot'::B2\")+1",
        "=INDIRECT(C2)+1",
        "=IFERROR(INDIRECT(\"'Sales Pivot'::B2\"),99)",
    ] {
        let mut w = Window::open();
        let initial = if formula.starts_with("=IFERROR") {
            formula
        } else {
            "1"
        };
        let i = w.with_table(
            "Sales",
            &[
                ["Kind", "Cost", "Address"],
                ["a", initial, "=\"'Sales Pivot'::B2\""],
            ],
        );
        w.go(i, 1, 1);
        w.rt.update(|s, tx| s.act("add-pivot", tx));
        if initial != formula {
            w.go(i, 1, 1);
            w.keys(&format!("{formula}\n"));
        }
        assert!(
            w.rt.state.project().tables.last().unwrap().failed,
            "{formula}"
        );
        if formula.starts_with("=IFERROR") {
            assert_eq!(
                w.rt.state.project().results.value(i, B2),
                crate::engine::Value::Num(99.0)
            );
        }
    }
}

#[test]
fn rows_are_summed_up_for_each_group() {
    let mut w = Window::open();
    w.with_table("Orders", &ORDERS);
    let sum = json!([{"column": "Amount", "how": "sum"}]);
    // Food and food are the same. The total at the end isn't an order.
    let by = [
        "Category | Amount (Sum)",
        "Food | $16.50",
        "Travel | $100.00",
        "(blank) | $1.00",
        "Grand Total | $117.50",
    ];
    let args = json!({"table": "Orders", "rows": ["Category"], "values": sum});
    assert_eq!(w.summary(args), by);
    let across = [
        "Category | Mar 1, 2026 | Mar 2, 2026 | Mar 4, 2026 | Grand Total",
        "Food | $12.50 | $4.00 |  | $16.50",
        "Travel | $80.00 |  | $20.00 | $100.00",
        "(blank) |  | $1.00 |  | $1.00",
        "Grand Total | $92.50 | $5.00 | $20.00 | $117.50",
    ];
    let args = json!({"table": "Orders", "rows": ["b"], "columns": ["Date"], "values": sum});
    assert_eq!(w.summary(args), across);
    let dates = json!({"table": "Orders", "rows": ["Date"], "values": sum, "plain": true});
    assert_eq!(w.summary(dates)[2], "2026-03-02 | 5");
}

#[test]
fn groups_can_be_within_each_other_and_summed_up_in_every_way() {
    let mut w = Window::open();
    w.with_table("Orders", &ORDERS);
    let all = ["sum", "count", "average", "min", "max"];
    let all = all.map(|how| json!({"column": "Amount", "how": how}));
    let args = json!({"table": "Orders", "rows": ["Category", "Shop"], "values": all});
    let rows = w.summary(args);
    assert!(rows[0].ends_with("Amount (Average) | Amount (Minimum) | Amount (Maximum)"));
    // A group is only named once, and the way it was first written.
    for (row, start) in [
        (1, "Food | Bakery | $4.00"),
        (2, " | Market | $12.50"),
        (3, "Travel | Rail | $80.00"),
        (4, " | Taxi | $20.00"),
        (6, "Grand Total |  | $117.50 | 5 | $23.50 | $1.00 | $80.00"),
    ] {
        assert!(rows[row].starts_with(start), "{}", rows[row]);
    }
    // Several values across, and only groups.
    let two = json!([{"column": "D", "how": "sum"}, {"column": "Shop", "how": "count"}]);
    let args = json!({"table": "Orders", "columns": ["Category"], "values": two});
    let rows = w.summary(args);
    assert!(rows[0].starts_with(" | Food · Amount (Sum) | Food · Shop (Count) | Travel · "));
    assert!(rows[1].ends_with(" | $100.00 | 2 | $1.00 | 1 | $117.50 | 5"));
    let args = json!({"table": "Orders", "rows": ["Category"]});
    assert_eq!(w.summary(args), ["Category", "Food", "Travel"]);
}

#[test]
fn an_error_counts_where_it_is_and_text_does_not() {
    let mut w = Window::open();
    let rows = [
        ["Who", "Points"],
        ["Ann", "1"],
        ["Bo", "=1/0"],
        ["Cy", "late"],
        ["Ann", "2"],
    ];
    w.with_table("Points", &rows);
    let all = ["sum", "count"].map(|how| json!({"column": "Points", "how": how}));
    let args = json!({"table": "Points", "rows": ["Who"], "values": all, "plain": true});
    let expected = [
        "Ann | 3 | 2",
        "Bo | #DIV/0! | 1",
        "Cy | null | 1",
        "Grand Total | #DIV/0! | 4",
    ];
    assert_eq!(w.summary(args)[1..], expected);
}

#[test]
fn a_summary_that_cannot_be_says_why() {
    let mut w = Window::open();
    let long: Vec<_> = (0..150).map(|n| [format!("Name {n}")]).collect();
    let long: Vec<_> = long.iter().map(|[name]| [name.as_str()]).collect();
    w.with_table("Long", &long);
    w.with_table("Twice", &[["Name", "name"], ["1", "2"]]);
    for (table, field, says) in [
        ("Long", "A", "151 columns, and there is room for 100"),
        ("Revenue", "Region", "It has Channel, Sales, Costs, Profit."),
        ("Twice", "name", "Use a letter"),
    ] {
        let args = json!({"table": table, "columns": [field]});
        let error = w.agent("summarize_table", args).unwrap_err();
        assert!(error.contains(says), "{error}");
    }
    let nothing = w.agent("summarize_table", json!({"table": "Revenue"}));
    assert!(nothing.unwrap_err().contains("Choose what"));
}

#[test]
fn only_a_row_of_nothing_but_totals_is_left_out() {
    let mut w = Window::open();
    w.with_table("Rates", &[["100"]]);
    let mut sum = |rows: &[[&str; 3]]| {
        let i = w.with_table("Costs", rows);
        let table = w.rt.state.project().tables[i].id;
        let values = json!([{"column": "B", "how": "sum"}]);
        let args = json!({"table": table, "values": values, "plain": true});
        let all = w.agent("summarize_table", args).unwrap();
        (all["rows"][1][1].clone(), all["left_out_total_row"].clone())
    };
    let head = ["Kind", "Amount", "Estimate"];
    let (food, more) = (["Food", "10", "5"], ["Food", "20", "7"]);
    // An amount that was typed makes it a row like the others, whatever else is in it.
    for (last, total) in [
        (["Food", "30", "=AVERAGE(C2:C3)"], json!(60)),
        (["Food", "=B3+5", "=SUM(B$2:B4)"], json!(55)),
        (["Food", "=SUM(B3:B3)", ""], json!(50)),
        (["Food", "=5*5", "=SUM(C2:C3)"], json!(55)),
        (["Food", "=C4+Rates::A1", "=SUM(C2:C3)"], json!(142)),
        (["Food", "=IF(A4=\"Food\",25,0)", "=SUM(C2:C3)"], json!(55)),
        (["", "=A4+25", "=SUM(C2:C3)"], json!(55)),
        (["Food", "=B4+1", "=SUM(C2:C3)"], json!("#CIRC!")),
        (["Food", "=B4+", "=SUM(C2:C3)"], json!("#ERROR!")),
        (["Food", "=SUM(C4:D4)", "=SUM(C2:C3)"], json!("#REF!")),
    ] {
        let found = sum(&[head, food, more, last]);
        assert_eq!(found, (total, json!(null)), "{last:?}");
    }
    // An error in the data is one in everything that goes back to its total.
    for (food, shown) in [(food, json!(30)), (["Food", "=1/0", "5"], json!("#DIV/0!"))] {
        for total in ["=SUM(B2:B3)", "=AVERAGE(Costs::B2:B3)"] {
            let last = ["", total, "=SUM(A4:B4)/2"];
            let found = sum(&[head, food, more, last]);
            assert_eq!(found, (shown.clone(), json!(4)), "{total}");
        }
    }
    let one = ["", "=SUM(B2:B2)", ""];
    assert_eq!(sum(&[head, food, one]).1, json!(3));
    // Words that only look like a formula.
    let i = w.with_table("Codes", &[["Code"], ["a"], ["=SUM(A2:A2)"]]);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let cell = Rect::cell(Pos::new(0, 2));
        p.tables[i].sheet.restyle(cell, |s| s.format = Format::Text);
        p.recalculate();
    });
    let codes = w.summary(json!({"table": "Codes", "rows": ["Code"]}));
    assert_eq!(codes, ["Code", "=SUM(A2:A2)", "a"]);
}

#[test]
fn closing_totals_agree_in_summaries_charts_and_sorting() {
    for (formula, total, amount, first) in [
        ("=SUM(B2,B3)", true, 30, 20.0),
        ("=AVERAGE('Amounts'::B2:B3)", true, 30, 20.0),
        ("=MAX(0,B3-5)", false, 45, 20.0),
        ("=SUM(B2:B3)+15", false, 75, 45.0),
    ] {
        let mut w = Window::open();
        let i = w.with_table(
            "Amounts",
            &[
                ["Kind", "Amount"],
                ["Tea", "10"],
                ["Coffee", "20"],
                ["", formula],
            ],
        );
        let id = w.rt.state.project().tables[i].id;
        let reply = w
            .agent(
                "summarize_table",
                json!({
                    "table": id, "values": [{"column": "Amount", "how": "sum"}], "plain": true
                }),
            )
            .unwrap();
        assert_eq!(
            reply["left_out_total_row"],
            if total { json!(4) } else { Json::Null }
        );
        assert_eq!(reply["rows"][1][1], json!(amount));
        w.go(i, 1, 1);
        w.tool("add-chart");
        assert_eq!(
            w.rt.state.project().charts[0].range.max.row,
            if total { 2 } else { 3 }
        );
        w.go(i, 1, 1);
        let before = w.rt.state.project().tables[i]
            .sheet
            .input(Pos::new(1, 3))
            .to_owned();
        w.run("sort-down");
        let p = w.rt.state.project();
        assert_eq!(p.results.value(i, Pos::new(1, 1)), Value::Num(first));
        let last = w.rt.state.project().tables[i].sheet.input(Pos::new(0, 3));
        assert_eq!(last, if total { "" } else { "Tea" });
        w.shortcut('z');
        assert_eq!(
            w.rt.state.project().tables[i].sheet.input(Pos::new(1, 3)),
            before
        );
    }
}

#[test]
fn closing_totals_follow_sparse_amounts_when_the_column_is_sorted() {
    for formula in ["=SUM(B2,B4)", "=SUM($B$2,$B$4)"] {
        let mut w = Window::open();
        let i = w.with_table(
            "Expenses",
            &[
                ["Kind", "Amount"],
                ["Tea", "10"],
                ["", ""],
                ["Coffee", "20"],
                ["Grand Total", formula],
            ],
        );
        let linked = w.with_table("Linked", &[["First"], ["=Expenses::B2"]]);
        let row = w.with_table("Whole Row", &[["First"], ["=SUM(Expenses::2:2)"]]);
        w.go(i, 1, 1);
        w.rt.click(&format!("table-{i}-col-1"));
        w.run("sort-down");
        assert!(w.rt.state.notice.is_none());
        let p = w.rt.state.project();
        assert_eq!(p.results.value(i, Pos::new(1, 4)), Value::Num(30.0));
        assert_eq!(p.results.value(linked, Pos::new(0, 1)), Value::Num(10.0));
        assert_eq!(p.results.value(row, Pos::new(0, 1)), Value::Num(10.0));
        assert_eq!(p.tables[i].sheet.input(Pos::new(0, 4)), "Grand Total");
        w.shortcut('z');
        assert_eq!(
            w.rt.state.project().tables[i].sheet.input(Pos::new(1, 4)),
            formula
        );
    }
}

#[test]
fn closing_totals_with_a_text_header_and_one_item_are_not_chart_points() {
    for formula in ["=SUM(B2:B2)", "=SUM(B1:B2)"] {
        let mut w = Window::open();
        let i = w.with_table(
            "Purchase",
            &[["Kind", "Amount"], ["Tea", "10"], ["Grand Total", formula]],
        );
        let id = w.rt.state.project().tables[i].id;
        let reply = w
            .agent(
                "summarize_table",
                json!({
                    "table": id, "values": [{"column": "Amount", "how": "sum"}], "plain": true
                }),
            )
            .unwrap();
        assert_eq!(reply["rows"][1][1], json!(10));
        w.go(i, 1, 1);
        w.tool("add-chart");
        assert_eq!(w.rt.state.project().charts[0].range.max.row, 1);
    }
}

#[test]
fn closing_totals_refuse_a_sort_that_would_split_a_range() {
    let mut w = Window::open();
    let i = w.with_table(
        "Amounts",
        &[
            ["Kind", "Amount"],
            ["Tea", "10"],
            ["Coffee", "30"],
            ["Milk", "20"],
            ["Grand Total", "=SUM(B2:B3)"],
        ],
    );
    w.go(i, 1, 1);
    w.rt.set_system_screen_reader(true);
    w.rt.take_announcements();
    w.run("sort-down");
    assert!(w.rt.state.notice.unwrap().contains("separate"));
    assert!(
        w.rt.take_announcements()
            .iter()
            .any(|(text, _)| text.contains("separate"))
    );
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].sheet.input(Pos::new(1, 1)), "10");
    assert_eq!(p.results.value(i, Pos::new(1, 4)), Value::Num(40.0));
    w.run("sort-more");
    w.rt.take_announcements();
    w.rt.click("sort-now");
    w.rt.frame(FRAME);
    assert!(
        w.rt.take_announcements()
            .iter()
            .any(|(text, _)| text.contains("separate"))
    );
}

#[test]
fn closing_totals_keep_partial_lookup_rows_together_or_refuse_the_sort() {
    for query in [
        "=VLOOKUP(\"Tea\",Prices::A2:C3,3,FALSE)",
        "=XLOOKUP(\"Tea\",Prices::A2:A3,Prices::C2:C3)",
        "=XLOOKUP(\"Tea\",Prices::A2:A3,Separate::A2:A3)",
    ] {
        let mut w = Window::open();
        let i = w.with_table(
            "Prices",
            &[
                ["Item", "Cost", "Price"],
                ["Tea", "10", "2"],
                ["Coffee", "20", "5"],
            ],
        );
        w.go(i, 0, 0);
        w.drag(
            w.at(&format!("table-{i}-A1")),
            w.at(&format!("table-{i}-B3")),
        );
        w.run("sort-up");
        assert_eq!(
            w.rt.state.project().tables[i].sheet.input(Pos::new(2, 1)),
            "2"
        );
        w.shortcut('z');
        w.with_table("Separate", &[["Price"], ["2"], ["5"]]);
        let lookup = w.with_table("Lookup", &[["Price"], [query]]);
        w.go(i, 0, 1);
        if !query.contains("Separate") {
            w.drag(
                w.at(&format!("table-{i}-A2")),
                w.at(&format!("table-{i}-B3")),
            );
        }
        w.run("sort-up");
        assert!(w.rt.state.notice.unwrap().contains("separate"));
        let p = w.rt.state.project();
        assert_eq!(p.tables[i].sheet.input(Pos::new(0, 1)), "Tea");
        assert_eq!(p.results.value(lookup, Pos::new(0, 1)), Value::Num(2.0));
    }
}

#[test]
fn closing_totals_sort_complete_inferred_rows_including_unused_columns() {
    let mut w = Window::open();
    let i = w.with_table(
        "Expenses",
        &[
            ["Kind", "Amount", "", ""],
            ["Tea", "10", "", ""],
            ["Coffee", "20", "", ""],
        ],
    );
    let linked = w.with_table("Whole Row", &[["First"], ["=SUM(Expenses::2:2)"]]);
    w.go(i, 1, 1);
    w.run("sort-down");
    assert!(w.rt.state.notice.is_none());
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].sheet.input(Pos::new(1, 1)), "20");
    assert_eq!(p.results.value(linked, Pos::new(0, 1)), Value::Num(10.0));
    w.go(i, 0, 1);
    w.keys("=B2/10\n");
    w.go(i, 0, 2);
    w.keys("=B3/10\n");
    w.go(i, 0, 1);
    w.run("hide-cols");
    w.shortcut('a');
    w.run("sort-up");
    w.run("show-cols");
    assert_eq!(
        w.rt.state.project().results.value(i, Pos::new(0, 1)),
        Value::Num(1.0)
    );
}

#[test]
fn closing_totals_refuse_a_sort_that_would_hide_running_data() {
    let mut w = Window::open();
    let i = w.with_table("Running", &[["1"], ["=SUM(A1:A1)"], ["=SUM(A1:A2)"]]);
    w.rt.update(|s, _| {
        s.project_mut().tables[i].sheet.header = false;
        s.project_mut().recalculate();
    });
    w.go(i, 0, 0);
    w.run("sort-down");
    assert!(w.rt.state.notice.unwrap().contains("count as data"));
    assert_eq!(
        w.rt.state.project().tables[i].sheet.input(Pos::new(0, 0)),
        "1"
    );
    let reply = w
        .agent(
            "summarize_table",
            json!({
                "table": "Running", "values": [{"column": "A", "how": "sum"}], "plain": true
            }),
        )
        .unwrap();
    assert_eq!(reply["rows"][1][1], json!(4));
}

#[test]
fn closing_totals_explicit_footers_keep_automatic_charts_growing() {
    let mut w = Window::open();
    let i = w.with_table(
        "Purchase",
        &[
            ["Kind", "Amount"],
            ["Tea", "10"],
            ["Grand Total", "=SUM(B2:B2)"],
        ],
    );
    w.go(i, 1, 1);
    w.run("footer");
    w.tool("add-chart");
    assert_eq!(w.rt.state.project().charts[0].range.max.row, 2);
    w.go(i, 1, 1);
    w.run("row-below");
    w.go(i, 1, 2);
    w.keys("20\n");
    assert_eq!(w.rt.state.project().charts[0].range.max.row, 3);
}

#[test]
fn groups_do_not_depend_on_the_order_of_the_rows() {
    let mut w = Window::open();
    let mut groups = |rows: &[[&str; 1]]| {
        let i = w.with_table("Mixed", rows);
        let id = w.rt.state.project().tables[i].id;
        w.summary(json!({"table": id, "rows": ["A"], "plain": true}))
    };
    let [a, b, c] = ["1000000000000000", "1000000000000001", "1000000000000002"];
    for rows in [[["No"], [b], [a], [c]], [["No"], [a], [c], [b]]] {
        assert_eq!(groups(&rows), ["No", a, b, c]);
    }
    let mixed = ["No", "TRUE", "b", "=0.1+0.2", "A", "0.3", "10", "-2"];
    let found = groups(&mixed.map(|text| [text]));
    assert_eq!((found.len(), &found[1]), (7, &"-2".to_string()));
    assert_eq!(found[3..], ["10", "A", "b", "true"]);
}

#[test]
fn a_pivot_table_sums_up_groups_and_follows_its_source() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    // Categories repeat and say more than days. Food and food are the same.
    let first = [
        ["Category", "Amount (Sum)"],
        ["Food", "$16.50"],
        ["Travel", "$100.00"],
        ["(blank)", "$1.00"],
        ["Grand Total", "$117.50"],
    ];
    assert_eq!(w.pivoted(), first);
    let p = w.rt.state.project();
    let (i, t) = (p.tables.len() - 1, p.tables.last().unwrap());
    assert_eq!(
        (t.name.as_str(), p.pivot_source(i)),
        ("Orders Pivot", Some(orders))
    );
    assert!(t.sheet.header && t.header_col && t.footer);
    assert_eq!(p.selected, [i]);

    // Everything that reads either of them is right at once, and one step takes it all back.
    let reader = w.with_table("Reader", &[["='Orders Pivot'::B5*2"]]);
    let twice = |w: &Window| w.rt.state.project().results.display(reader, Pos::new(0, 0));
    assert_eq!(twice(&w), "$235.00");
    w.go(orders, 1, 6);
    w.keys("Books\n");
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].rows, 6);
    assert_eq!(p.results.display(i, Pos::new(0, 1)), "Books");
    assert_eq!(twice(&w), "$2.00", "B5 is another group now");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[i].rows, 5);
    assert_eq!(twice(&w), "$235.00");
}

#[test]
fn totals_of_the_source_are_not_counted_again() {
    let mut w = Window::open();
    w.go(0, 1, 1);
    w.act("add-pivot");
    let shown = w.pivoted();
    assert_eq!(
        shown[0],
        ["Channel", "Sales (Sum)", "Costs (Sum)", "Profit (Sum)"]
    );
    assert_eq!(shown.len(), 6);
    assert_eq!(
        shown[5],
        ["Grand Total", "$12,000.00", "$5,200.00", "$6,800.00"]
    );
    w.go(0, 1, 1);
    w.drag(w.at("table-0-B2"), w.at("table-0-C5"));
    w.tool("total-sum");
    assert_eq!(w.pivoted(), shown);
    // An error in one group is an error there and in the total.
    w.go(0, 1, 1);
    w.keys("=1/0\n");
    let shown = w.pivoted();
    let sales = [1, 2, 5].map(|row| shown[row][1].as_str());
    assert_eq!(sales, ["$1,600.00", "#DIV/0!", "#DIV/0!"]);
}

#[test]
fn nobody_changes_the_cells_of_a_pivot_table() {
    let mut w = Window::open();
    w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    let i = w.rt.state.project().tables.len() - 1;
    let before = w.pivoted();
    let mut tried = 0;
    let mut refused = |w: &mut Window, what: &str| {
        assert_eq!(w.pivoted(), before, "{what}");
        let s = &mut w.rt.state;
        assert!(s.editing.is_none() && s.noting.is_none(), "{what}");
        assert_eq!(s.notice.take(), Some(super::pivot::FIXED), "{what}");
        tried += 1;
    };
    w.go(i, 1, 1);
    w.keys("5");
    refused(&mut w, "typing");
    w.press(Key::Delete);
    refused(&mut w, "Delete");
    w.command('t', true);
    refused(&mut w, "Total");
    w.press(Key::Enter);
    refused(&mut w, "Return");
    w.shortcut('b');
    refused(&mut w, "bold");
    w.go(0, 1, 1);
    w.shortcut('c');
    w.go(i, 1, 1);
    w.shortcut('v');
    refused(&mut w, "paste");
    w.shortcut('x');
    refused(&mut w, "cut");
    for id in "row-above delete-cols sort-up percent note hide-rows".split(' ') {
        assert!(!w.rt.state.available(id), "{id}");
        w.act(id);
        refused(&mut w, id);
    }
    for id in ["filter:0:1", "sort-down:1"] {
        w.rt.update(|s, tx| s.command(id, tx));
        refused(&mut w, id);
    }
    assert_eq!(tried, 15);
    assert!(w.rt.find(&format!("table-{i}-resize")).is_none());
    assert!(!w.rt.state.can_fill());
    // Its title, width and colors are one's own.
    assert!(w.rt.state.available("fit-columns") && w.rt.state.available("banded"));
    assert!(w.rt.state.available("add-chart"));
    // Reading is fine, and so is an ordinary cell afterwards.
    w.shortcut('c');
    w.go(0, 1, 2);
    w.shortcut('v');
    assert_eq!(w.input(0, 1, 2), "16.5");
}

#[test]
fn a_pivot_table_says_what_it_cannot_do() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    let pivot = orders + 1;
    // Its source reads it, so that it could never be right.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let total = "='Orders Pivot'::B5+1";
        p.tables[orders].sheet.enter(Pos::new(3, 1), total);
        p.recalculate();
    });
    assert!(
        w.pivoted()[0][0].contains("its source reads it"),
        "{:?}",
        w.pivoted()
    );
    let settled = w.pivoted();
    w.rt.update(|s, _| s.project_mut().recalculate());
    assert_eq!(w.pivoted(), settled);
    w.shortcut('z');
    assert_eq!(w.pivoted()[4][1], "$117.50");
    // A share of the total beside the data isn't among what it reads.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[orders]
            .sheet
            .enter(Pos::new(2, 1), "=D2/'Orders Pivot'::B5");
        p.recalculate();
    });
    assert_eq!(w.pivoted()[4][1], "$117.50");
    let share = |w: &Window| w.rt.state.project().results.display(orders, Pos::new(2, 1));
    assert_eq!(share(&w), "0.1063829787");
    // Chance is the same for a cell until the next change, however much of it others need, which
    // here depends on the last digit of what the pivot table said the last time.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let sheet = &mut p.tables[orders].sheet;
        let need = "=IF(MOD(INT('Orders Pivot'::B5*1000),2)=0,RAND(),0)";
        sheet.enter(Pos::new(2, 1), need);
        sheet.enter(Pos::new(3, 1), "=RAND()+RAND()");
        sheet.enter(Pos::new(2, 2), "=SUM(D2:D7)");
        for _ in 0..20 {
            p.recalculate();
            let value = |i, col, row| p.results.value(i, Pos::new(col, row)).as_num().unwrap();
            assert_eq!(value(orders, 2, 2), value(pivot, 1, 4));
        }
    });

    // More groups than there is room for.
    let long: Vec<_> = (0..150)
        .map(|n| [format!("Name {n}"), "1".into()])
        .collect();
    let long: Vec<_> = long.iter().map(|[a, b]| [a.as_str(), b.as_str()]).collect();
    w.rt.update(|s, _| s.project_mut().selected = vec![pivot]);
    w.act("delete");
    w.with_table("Long", &long);
    w.act("add-pivot");
    assert_eq!(w.pivoted().len(), 151);
    w.pivot(|p| p.cols = std::mem::take(&mut p.rows));
    assert!(
        w.pivoted()[0][0].contains("151 columns, and there is room for 100"),
        "{:?}",
        w.pivoted()
    );
    let empty = w.with_table("Empty", &[["", ""], ["", ""]]);
    w.act("add-pivot");
    assert_eq!(w.rt.state.project().tables.len() - 1, empty);
    assert!(w.rt.state.notice.unwrap().contains("nothing in this table"));
}

#[test]
fn charts_and_the_selection_stay_inside_a_pivot_table_that_shrinks() {
    let file = Workspace::new();
    let mut w = file.open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    let i = orders + 1;
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.selected.clear();
        (p.active, p.far) = ((i, Pos::new(0, 1)), Some(Pos::new(1, 4)));
        s.act("add-chart", tx);
    });
    let range = |from, to| Rect::new(Pos::new(0, from), Pos::new(1, to));
    let ranges = |w: &Window| {
        let p = w.rt.state.project();
        (p.charts[0].range, p.range())
    };
    // Without the row in no category there is one group less. What someone types is worked out
    // when they click, maybe on the row that goes away.
    w.go(orders, 1, 4);
    w.keys("Food");
    w.rt.update(|s, tx| {
        let press = |phase| commands::Press {
            phase,
            at: None,
            clicks: 1,
            shift: false,
            cmd: false,
            cancelled: false,
        };
        s.pointer(i, commands::Target::Row(4), press(rune::Phase::Down), tx);
        s.pointer(i, commands::Target::Row(4), press(rune::Phase::Up), tx);
    });
    assert_eq!(ranges(&w), (range(1, 3), range(3, 3)));
    w.rt.frame(1.0);
    let shown = w.pivoted();
    drop(w);

    // Overnight even more groups can go, as with TODAY() in the source. It opens all the same,
    // also with a chart whose data someone was choosing.
    let mut saved: Json = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    let p = &mut saved["projects"][0];
    let table = &mut p["tables"][i];
    (table["rows"], table["cols"]) = (json!(9), json!(3));
    p["charts"][0]["range"] = json!([0, 1, 2, 8]);
    (p["chart"], p["far"]) = (json!(0), json!([2, 8]));
    saved["chart_preview"] = json!({"table": i, "range": [0, 1, 2, 8]});
    std::fs::write(file.path(), saved.to_string()).unwrap();
    let mut w = file.open();
    assert_eq!((w.pivoted(), &w.rt.state.chart_data), (shown, &None));
    assert_eq!(ranges(&w).0, range(1, 3));
    assert_eq!(w.rt.state.project().pivot_source(i), Some(orders));
    w.go(orders, 3, 1);
    w.keys("$100\n");
    assert_eq!(w.pivoted()[1], ["Food", "$105.00"]);
    // A preview from before the table got smaller isn't taken over.
    w.rt.update(|s, _| {
        s.project_mut().chart = Some(0);
        s.chart_data = Some((i, range(1, 9)));
    });
    w.rt.click("chart-apply");
    assert_eq!(ranges(&w).0, range(1, 3));
}

#[test]
fn a_pivot_table_follows_what_is_a_heading_or_a_footer_and_what_is_missing() {
    let mut w = Window::open();
    let rows = [
        ["Receipt", "Kind", "Cost"],
        ["R1", "a", "1"],
        ["R2", "A", "2"],
        ["", "b", "4"],
    ];
    let i = w.with_table("Costs", &rows);
    w.act("add-pivot");
    // A receipt that is missing doesn't make them repeat themselves, but a and A do.
    assert_eq!(w.pivoted()[0], ["Kind", "Cost (Sum)"]);
    let total = |w: &Window| w.pivoted().last().unwrap()[1].clone();
    assert_eq!(total(&w), "7");
    w.rt.update(|s, _| s.project_mut().selected = vec![i]);
    w.act("footer");
    assert_eq!(total(&w), "7");
    assert!(w.rt.state.project().tables[i].is_footer(4));
    w.rt.frame(FRAME);
    w.reveal_control("table-footer");
    w.rt.click("table-footer");
    assert_eq!(total(&w), "7");
    w.act("header");
    assert_eq!(w.pivoted()[0], ["Column B", "Column C (Sum)"]);
}

#[test]
fn a_pivot_table_follows_columns_and_outlives_its_source() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    let i = orders + 1;
    let fields = |w: &Window, i: usize| {
        let pivot = w.rt.state.project().tables[i].pivot.clone().unwrap();
        (pivot.rows[0].col, pivot.values.first().map(|m| m.col))
    };
    w.go(orders, 1, 1);
    w.act("col-left");
    assert_eq!(fields(&w, i), (2, Some(4)));
    assert_eq!(w.pivoted()[4], ["Grand Total", "$117.50"]);
    w.go(orders, 4, 1);
    w.act("delete-cols");
    assert_eq!(fields(&w, i), (2, None));
    w.shortcut('z');

    // Copied together, the copy reads the copy. Alone, it goes on reading the original.
    w.rt.update(|s, _| s.project_mut().selected = vec![orders, i]);
    w.act("duplicate");
    let source = |w: &Window, i: usize| w.rt.state.project().pivot_source(i);
    assert_eq!(
        (source(&w, i), source(&w, i + 2)),
        (Some(orders), Some(orders + 2))
    );
    w.rt.update(|s, _| s.project_mut().selected = vec![i]);
    w.act("duplicate");
    assert_eq!(source(&w, i + 3), Some(orders));
    w.act("duplicate-canvas");
    let p = w.rt.state.project();
    assert_eq!((w.rt.state.current, p.pivot_source(i)), (1, Some(orders)));
    assert_ne!(
        p.tables[orders].id,
        w.rt.state.projects[0].tables[orders].id
    );

    // Without its source it keeps what it shows.
    let before = w.rt.state.project().results.display(i, Pos::new(1, 4));
    w.rt.update(|s, _| s.project_mut().selected = vec![orders]);
    w.act("delete");
    let said = &w.rt.state.said.as_ref().unwrap().message;
    assert!(
        said.ends_with("pivot tables keep what they show."),
        "{said}"
    );
    let p = w.rt.state.project();
    assert_eq!(p.tables[i - 1].name, "Orders Pivot");
    assert!(p.tables[i - 1].pivot.is_none());
    assert_eq!(p.results.display(i - 1, Pos::new(1, 4)), before);
    w.shortcut('z');
    assert_eq!(source(&w, i), Some(orders));

    // Cut or pasted without its source, it says so as well.
    let said = |w: &Window| w.rt.state.said.as_ref().unwrap().message.clone();
    w.rt.update(|s, _| s.project_mut().selected = vec![i]);
    w.shortcut('c');
    w.act("new");
    w.keys("\n");
    w.shortcut('v');
    let alone = "keeps what it shows, as an ordinary table.";
    assert!(said(&w).ends_with(alone), "{}", said(&w));
    let p = w.rt.state.project();
    assert!(p.tables.last().unwrap().pivot.is_none());
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    w.rt.update(|s, _| s.project_mut().selected = vec![orders]);
    w.shortcut('x');
    assert_eq!(said(&w), format!("“Orders Pivot” {alone}"));
}

#[test]
fn a_chart_of_all_groups_goes_on_showing_all_of_them() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    let i = orders + 1;
    // All groups, all of them with their total, two of them, and only the total.
    let rows = [(0, 3), (1, 4), (1, 2), (4, 4)];
    w.rt.update(|s, tx| {
        for (from, to) in rows {
            let p = s.project_mut();
            (p.selected, p.chart) = (vec![], None);
            (p.active, p.far) = ((i, Pos::new(0, from)), Some(Pos::new(1, to)));
            s.act("add-chart", tx);
        }
    });
    let shown = |w: &Window| {
        let charts = w.rt.state.project().charts.iter();
        let rows = charts.map(|c| (c.range.min.row, c.range.max.row));
        rows.collect::<Vec<_>>()
    };
    let type_in = |w: &mut Window, row, text: &str| {
        w.go(orders, 1, row);
        w.keys(text);
    };
    type_in(&mut w, 6, "Books\n");
    assert_eq!(shown(&w), [(0, 4), (1, 5), (1, 2), (5, 5)]);
    for row in [2, 4, 6] {
        type_in(&mut w, row, "Food\n");
    }
    assert_eq!(w.pivoted().len(), 3);
    assert_eq!(shown(&w), [(0, 1), (1, 2), (1, 1), (2, 2)]);
    // An error for a while changes nothing, whichever part they show.
    w.go(orders, 3, 2);
    w.keys("='Orders Pivot'::B3\n");
    assert!(w.pivoted()[0][0].contains("its source reads it"));
    w.go(orders, 3, 2);
    w.keys("7\n");
    assert_eq!(shown(&w), [(0, 1), (1, 2), (1, 1), (2, 2)]);
    // Two of the groups stay two, also after they were all there is for a while.
    type_in(&mut w, 6, "Books\n");
    assert_eq!(shown(&w), [(0, 2), (1, 3), (1, 1), (3, 3)]);
    // Without any rows there is nothing to show for a while.
    w.go(orders, 0, 1);
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.far = Some(Pos::new(3, 6));
        s.act("delete", tx);
    });
    type_in(&mut w, 1, "Tea\n");
    type_in(&mut w, 2, "Milk\n");
    assert_eq!(shown(&w)[0], (0, 2), "{:?}", w.pivoted());
}

#[test]
fn a_round_of_the_calculation_with_fewer_groups_leaves_no_trace() {
    let mut w = Window::open();
    let sales = w.with_table("Sales", &[["Kind", "Cost"], ["a", "1"]]);
    w.act("add-pivot");
    let when = |name: &str| format!("=IF(Sales::B2='Sales Pivot'::B2,\"{name}\",\"Pending\")");
    let [a, b, c] = ["Food", "Books", "Toys"].map(when);
    let rows = [["Kind", "Cost"], [&a, "1"], [&b, "2"], [&c, "3"]];
    w.with_table("Later", &rows);
    w.act("add-pivot");
    let i = w.rt.state.project().tables.len() - 1;
    assert_eq!(w.pivoted().len(), 5);
    w.rt.update(|s, tx| {
        s.project_mut().tables[i].heights.insert(3, 50.0);
        s.act("add-chart", tx);
    });
    let state = |w: &Window| {
        let p = w.rt.state.project();
        (p.charts[0].range.max, p.tables[i].heights.clone())
    };
    let before = state(&w);
    w.go(sales, 1, 1);
    w.keys("2\n");
    assert_eq!((w.pivoted().len(), state(&w)), (5, before));
}

#[test]
fn calling_off_a_smaller_table_gives_it_back_all_of_its_columns() {
    let file = Workspace::new();
    let mut w = file.open();
    let orders = w.with_table("Orders", &ORDERS);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        // One column is left where two are needed, and the last of Revenue is only bold.
        let t = &mut p.tables[0];
        let last = Rect::new(Pos::new(t.cols - 1, 0), Pos::new(t.cols - 1, t.rows - 1));
        t.sheet.clear(last);
        t.sheet.restyle(last, |style| style.bold = true);
        while p.free_columns() > 1 {
            let mut table = Table::new("Wide", Sheet::default());
            table.cols = (p.free_columns() - 1).min(100);
            table.position.set([0.0, 5000.0]);
            p.put_tables(vec![table]).unwrap();
        }
        p.recalculate();
        p.selected = vec![orders];
    });
    w.act("add-pivot");
    let says = "2 columns, and there is room for 1";
    assert!(w.pivoted()[0][0].contains(says), "{:?}", w.pivoted());
    let before = w.rt.state.project().tables[0].cols;
    w.rt.update(|s, tx| s.jump_table(0, tx));
    w.rt.frame(1.0);
    let (x, y) = w.at("table-0-resize");
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_move(x - 100.0, y);
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().tables[0].cols < before);
    w.keys("\x1b");
    w.rt.pointer_up(x - 100.0, y);
    w.rt.frame(1.0);
    assert_eq!(w.rt.state.project().tables[0].cols, before);
    assert!(w.pivoted()[0][0].contains(says));
    drop(w);
    assert_eq!(file.open().rt.state.project().tables[0].cols, before);
}

#[test]
fn chance_and_other_cells_stay_as_they_are_when_nothing_was_changed() {
    let mut w = Window::open();
    let once = w.with_table("Once", &[["Kind", "Cost"], ["a", "1"]]);
    w.act("add-pivot");
    w.with_table("Coin", &[["", ""], ["", "=RANDBETWEEN(0,1)"]]);
    w.go(once, 1, 1);
    w.keys("=1/Coin::B2\n");
    let shown = |w: &Window, i: usize, row| {
        let p = w.rt.state.project();
        p.results.display(i, Pos::new(1, row))
    };
    // An error takes more room among the formulas than a number.
    for _ in 0..20 {
        w.rt.update(|s, _| s.project_mut().recalculate());
        assert_eq!(shown(&w, once, 1), shown(&w, once + 1, 1));
    }
    let luck = w.with_table("Luck", &[["Kind", "Cost"], ["a", "=RAND()"]]);
    w.act("add-pivot");
    let before = shown(&w, luck, 1);
    w.rt.update(|s, _| s.project_mut().selected = vec![luck]);
    w.act("banded");
    w.act("gridlines");
    w.act("undo");
    // Words that only a pivot table has can't be replaced.
    w.act("find-replace");
    w.rt.frame(FRAME);
    w.keys("Grand Total");
    w.rt.click("replace-all");
    w.rt.frame(FRAME);
    let said = &w.rt.state.said.as_ref().unwrap().message;
    assert!(said.contains("format or pivot table"), "{said}");
    w.act("find-replace");
    w.rt.frame(FRAME);
    w.rt.click("find-next");
    w.rt.click("replace-one");
    assert_eq!(w.rt.state.notice, Some(super::pivot::FIXED));
    w.rt.click("replace-all");
    assert_eq!((shown(&w, luck, 1), w.rt.state.notice), (before, None));
}

#[test]
fn a_long_chain_that_starts_at_a_pivot_table_is_no_circle() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    w.with_table("Chain", &[["='Orders Pivot'::B5"]]);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let chain = p.tables.last_mut().unwrap();
        chain.rows = 2000;
        for row in 1..2000 {
            chain.sheet.enter(Pos::new(0, row), &format!("=A{row}+1"));
        }
        // Reading its end from a column that the pivot table doesn't read is fine as well.
        p.tables[orders]
            .sheet
            .enter(Pos::new(2, 1), "=Chain::A2000");
        p.recalculate();
    });
    let shop = |w: &Window| w.rt.state.project().results.display(orders, Pos::new(2, 1));
    assert_eq!(shop(&w), "$2,116.50");
    // From one that it reads, the circle closes at the far end.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[orders].sheet.enter(Pos::new(3, 1), "=C2");
        p.recalculate();
        let says = p.results.display(orders + 1, Pos::new(0, 0));
        assert!(says.contains("its source reads it"), "{says}");
    });
}

#[test]
fn a_pivot_table_comes_back_when_its_source_stops_reading_it() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    let switch = w.with_table("Switch", &[["0", "=IF(A1=1,1,2)"]]);
    w.rt.update(|s, _| {
        let total = "=SUMIF(Switch::A1:A1,1,'Orders Pivot'::B5)+5";
        s.project_mut().tables[orders]
            .sheet
            .enter(Pos::new(3, 1), total);
    });
    let mut shown = |input: &str| {
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.tables[switch].sheet.enter(Pos::new(0, 0), input);
            p.recalculate();
        });
        let results = &w.rt.state.project().results;
        [0, 4].map(|row| results.display(orders + 1, Pos::new(row.min(1), row)))
    };
    let before = shown("0");
    assert!(shown("1")[0].contains("its source reads it"));
    assert_eq!(shown("0"), before);
}

#[test]
fn a_pivot_table_from_the_clipboard_finds_its_columns_again() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    let i = orders + 1;
    // The look of a whole table is free, unlike that of its cells.
    w.act("copy-style");
    assert!(w.rt.state.available("paste-style"));
    let shown = w.pivoted();
    w.shortcut('c');
    w.go(orders, 1, 1);
    w.act("col-left");
    let paste = |w: &mut Window| {
        w.rt.update(|s, _| s.project_mut().selected = vec![i]);
        w.shortcut('v');
        let last = w.rt.state.project().tables.last().unwrap();
        (w.pivoted(), last.pivot.is_some())
    };
    assert_eq!(paste(&mut w), (shown.clone(), true));
    // Another one in its place isn't the same column, whatever it is called.
    w.go(orders, 2, 1);
    w.act("delete-cols");
    w.act("col-left");
    w.go(orders, 1, 0);
    w.keys("Kind\n");
    assert_eq!(paste(&mut w), (shown, false));
    let said = &w.rt.state.said.as_ref().unwrap().message;
    assert!(said.contains("as an ordinary table"), "{said}");

    // Two of one source each find theirs once. Another column in the place of one isn't it.
    let costs = w.with_table("Costs", &[["Kind", "Cost", "Tax"], ["a", "1", "9"]]);
    w.act("add-pivot");
    w.pivot(|p| _ = p.values.pop());
    w.act("duplicate");
    let shown = w.pivoted();
    let copied = |s: &mut Canvas| s.project_mut().selected = vec![costs + 1, costs + 2];
    let pasted = |w: &mut Window| {
        w.rt.update(|s, _| copied(s));
        w.shortcut('v');
        let p = w.rt.state.project();
        let last = p.tables[p.tables.len() - 2..].iter();
        (w.pivoted(), last.filter(|t| t.pivot.is_some()).count())
    };
    w.rt.update(|s, _| copied(s));
    w.shortcut('c');
    w.go(costs, 0, 1);
    w.act("col-left");
    assert_eq!(pasted(&mut w), (shown.clone(), 2));
    w.act("undo");
    w.act("undo");
    w.go(costs, 2, 1);
    w.act("col-right");
    w.go(costs, 1, 1);
    w.act("delete-cols");
    assert_eq!(pasted(&mut w), (shown, 0));
}

#[test]
fn a_table_that_compares_a_source_with_its_pivot_table_opens_as_it_was() {
    let file = Workspace::new();
    let mut w = file.open();
    // What the source holds is another number the next time.
    w.with_table("Sales", &[["Kind", "Cost"], ["a", "=RAND()"]]);
    w.act("add-pivot");
    let check = "=IF(Sales::B2='Sales Pivot'::B2,\"same\",\"other\")";
    let i = w.with_table("Check", &[["Result"], [check], [""]]);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[i].hidden_rows.insert(0);
        p.keep_rows(
            i,
            0,
            Some(filters::Keep::Values(["same".to_owned()].into())),
        );
    });
    w.go(i, 0, 1);
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.active, (i, Pos::new(0, 1)));
    assert_eq!(p.tables[i].visible_rows().collect::<Vec<_>>(), [1]);
}

#[test]
fn charts_stay_inside_when_chance_decides_how_many_groups_there_are() {
    let mut w = Window::open();
    let coin = "=IF(RAND()<0.5,\"A\",\"B\")";
    w.with_table("Coins", &[["Side", "Bet"], [coin, "1"], [coin, "2"]]);
    w.act("add-pivot");
    w.act("add-chart");
    for _ in 0..12 {
        w.act("duplicate-canvas");
        w.keys("\n");
        let p = w.rt.state.project();
        let (chart, t) = (&p.charts[0], p.tables.last().unwrap());
        assert_eq!(
            chart.range.max.row + 2,
            t.rows,
            "all groups without their total"
        );
    }
    // A row that comes with what is typed there is worked out together with it.
    let same = |name| format!("=IF(ROWS(C:C)=B4,\"{name}\",\"C\")");
    let [a, b] = ["A", "B"].map(same);
    let rows = [
        ["Kind", "Rows", ""],
        [&a, "1", ""],
        [&b, "2", ""],
        ["C", "4", ""],
    ];
    let source = w.with_table("Rows", &rows);
    w.act("add-pivot");
    w.rt.update(|s, _| _ = s.project_mut().tables[source + 1].heights.insert(3, 50.0));
    w.go(source, 1, 3);
    w.keys("5\n");
    let p = w.rt.state.project();
    assert_eq!((p.tables[source].rows, w.pivoted().len()), (5, 5));
    assert_eq!(p.tables[source + 1].heights.get(&3), Some(&50.0));
}

#[test]
fn the_fields_of_a_pivot_table_are_chosen_in_the_inspector() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    w.rt.frame(FRAME);
    let choose = |w: &mut Window, key: &str, action: &str| {
        w.rt.click(key);
        w.rt.frame(FRAME);
        w.pick(action);
    };
    // Groups across.
    choose(&mut w, "pivot-add-cols", "0");
    let across = [
        "Category|Mar 1, 2026|Mar 2, 2026|Mar 4, 2026|Grand Total",
        "Food|$12.50|$4.00||$16.50",
        "Travel|$80.00||$20.00|$100.00",
        "(blank)||$1.00||$1.00",
        "Grand Total|$92.50|$5.00|$20.00|$117.50",
    ];
    let lines = |w: &Window| {
        w.pivoted()
            .iter()
            .map(|row| row.join("|"))
            .collect::<Vec<_>>()
    };
    assert_eq!(lines(&w), across);
    // The other way around, and back.
    choose(&mut w, "pivot-cols-0", "across");
    assert_eq!(lines(&w)[1], "Food|Mar 1, 2026|$12.50");
    choose(&mut w, "pivot-rows-0", "down");
    assert_eq!(lines(&w)[1], "Mar 1, 2026|Food|$12.50");
    w.rt.click("pivot-remove-rows-0");
    choose(&mut w, "pivot-add-rows", "2");
    // Every way to sum up, each in a column of its own. Words are counted.
    for (n, how) in ["Count", "Average", "Minimum", "Maximum"]
        .into_iter()
        .enumerate()
    {
        choose(&mut w, "pivot-add-values", "3");
        choose(&mut w, &format!("pivot-values-{}", n + 1), how);
    }
    choose(&mut w, "pivot-add-values", "2");
    let shown = lines(&w);
    let head = "Category|Shop|Amount (Sum)|Amount (Count)|Amount (Average)|Amount (Minimum)|";
    assert!(shown[0].starts_with(head), "{}", shown[0]);
    // A group is only named once.
    assert!(shown[1].starts_with("Food|Bakery|$4.00"));
    assert!(shown[2].starts_with("|Market|$12.50"));
    assert_eq!(shown[6], "Grand Total||$117.50|5|$23.50|$1.00|$80.00|5");
    choose(&mut w, "pivot-values-1", "up");
    assert!(lines(&w)[6].starts_with("Grand Total||5|$117.50|"));

    // Only groups, only totals, and nothing at all. Undo brings it back step by step.
    for _ in 0..6 {
        w.rt.click("pivot-remove-values-0");
        w.rt.frame(FRAME);
    }
    assert_eq!(lines(&w)[..2], ["Category|Shop", "Food|Bakery"]);
    for _ in 0..2 {
        w.rt.click("pivot-remove-rows-0");
        w.rt.frame(FRAME);
    }
    assert!(lines(&w)[0].starts_with("Choose what this pivot table shows."));
    choose(&mut w, "pivot-add-values", "3");
    assert_eq!(lines(&w), ["|Amount (Sum)", "Grand Total|$117.50"]);
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(lines(&w)[1], "Bakery");

    // A menu that is still open when its fields change does nothing any more.
    w.rt.click("pivot-add-values");
    w.rt.frame(FRAME);
    w.rt.update(|s, _| s.project_mut().tables[orders].sheet.header = false);
    w.go(orders, 2, 1);
    w.act("delete-cols");
    let before = lines(&w);
    w.pick("3");
    assert_eq!(lines(&w), before);
    assert!(w.rt.state.notice.unwrap().contains("Choose again"));
    w.shortcut('z');

    // Its cells offer what can be done with them, and its headings follow the fields.
    w.rt.update(|s, _| s.project_mut().selected = vec![orders + 1]);
    w.rt.frame(FRAME);
    assert!(w.rt.find("table-header").is_none() && w.rt.find("table-banded").is_some());
    w.menu(&format!("table-{}-A2", orders + 1), "copy");
    assert!(w.rt.find("pivot-inspector").is_some());

    // A chart of all groups shows all of them across as well, without the totals.
    let orders = w.with_table("Again", &ORDERS);
    w.act("add-pivot");
    w.act("add-chart");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        (p.chart, p.selected) = (None, vec![orders + 1]);
    });
    w.rt.frame(FRAME);
    choose(&mut w, "pivot-add-cols", "0");
    let range = w.rt.state.project().charts[0].range;
    assert_eq!(range, Rect::new(Pos::new(0, 0), Pos::new(3, 3)));

    // Two columns with the same heading are told apart by their letters.
    w.with_table("Twice", &[["Kind", "Cost", "cost"], ["a", "1", "2"]]);
    w.act("add-pivot");
    // The keyboard gets to every one of them.
    w.press(Key::Function(6));
    let mut at = vec![];
    for _ in 0..60 {
        w.press(Key::Tab);
        let tree = w.rt.accessibility_tree();
        let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        at.extend(node.and_then(|(_, node)| node.label().map(str::to_owned)));
    }
    for name in [
        "Add a field to Columns",
        "Cost (B), Sum. Values",
        "cost (C), Sum. Values",
        "Remove cost (C), Sum from values",
    ] {
        assert!(at.iter().any(|label| label == name), "{name}: {at:?}");
    }
}

#[test]
fn values_can_be_summed_up_with_statistics() {
    let mut w = Window::open();
    w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    let all = [How::Median, How::Product, How::Deviation, How::Variance];
    let all = all.map(|how| Measure {
        col: 3,
        how,
        show_as: pivot::ShowAs::Values,
    });
    let unique = Measure {
        col: 1,
        how: How::Unique,
        show_as: pivot::ShowAs::Values,
    };
    w.pivot(|p| p.values = [&[unique][..], &all].concat());
    let head = "Category|Category (Count Unique)|Amount (Median)|Amount (Product)|\
                Amount (Standard Deviation)|Amount (Variance)";
    let lines = w
        .pivoted()
        .iter()
        .map(|row| row.join("|"))
        .collect::<Vec<_>>();
    assert_eq!(lines[0], head);
    // One amount alone has no spread.
    let expected = [
        "Food|1|$8.25|50|$6.01|36.125",
        "Travel|1|$50.00|1600|$42.43|1800",
        "(blank)|0|$1.00|1||",
        "Grand Total|2|$12.50|80000|$32.45|1053",
    ];
    assert_eq!(lines[1..], expected);

    // The order of the rows makes no difference, however large it gets on the way.
    let mut product = |amounts: [&str; 4]| {
        let rows = amounts.map(|amount| ["a", amount]);
        let i = w.with_table("Large", &[&[["Kind", "Amount"]][..], &rows].concat());
        let table = w.rt.state.project().tables[i].id;
        let values = json!([{"column": "B", "how": "product"}]);
        w.summary(json!({"table": table, "values": values, "plain": true}))[1].clone()
    };
    assert_eq!(product(["1e200", "1e200", "0", "3"]), "Grand Total | 0");
    assert_eq!(
        product(["1e200", "1e200", "1e-200", "1e-200"]),
        "Grand Total | 1"
    );
    assert_eq!(
        product(["-1e200", "1e200", "2", "3"]),
        "Grand Total | #NUM!"
    );
}

#[test]
fn amounts_in_columns_with_many_blanks_are_summed_up() {
    let mut w = Window::open();
    let rows = [
        ["Category", "Cash", "Card"],
        ["Food", "$5", ""],
        ["Rent", "", "$900"],
        ["Food", "$7", ""],
        ["Rent", "", "$50"],
    ];
    w.with_table("Expenses", &rows);
    w.act("add-pivot");
    let shown = w.pivoted();
    assert_eq!(shown[0], ["Category", "Cash (Sum)", "Card (Sum)"]);
    assert_eq!(shown[3], ["Grand Total", "$12.00", "$950.00"]);
}

#[test]
fn whoever_reads_a_pivot_table_that_cannot_be_shown_gets_no_number() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    w.with_table("Reader", &[["='Orders Pivot'::B5*2"]]);
    w.rt.update(|s, _| s.project_mut().selected = vec![orders + 1]);
    w.act("add-pivot");
    w.act("add-chart");
    let state = |w: &Window| {
        let p = w.rt.state.project();
        let says = p.results.display(orders + 3, Pos::new(0, 0));
        let read = p.results.display(orders + 2, Pos::new(0, 0));
        (read, says, p.charts[0].range)
    };
    let before = state(&w);
    assert_eq!(before.0, "$235.00");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[orders + 1].pivot.as_mut().unwrap().rows.clear();
        p.tables[orders + 1].pivot.as_mut().unwrap().values.clear();
        p.recalculate();
    });
    let (read, says, range) = state(&w);
    assert_eq!((read.as_str(), range), ("#N/A", before.2));
    assert!(says.contains("“Orders Pivot” can’t be shown"), "{says}");
    w.act("undo");
    assert_eq!(state(&w), before);
}

#[test]
fn a_message_has_the_size_from_before_and_not_that_of_a_round_in_between() {
    let mut w = Window::open();
    let sales = w.with_table("Sales", &[["Kind", "Cost"], ["a", "1"]]);
    w.act("add-pivot");
    let group = "=IF(Sales::$B$2=1,MOD(ROW(),3),IF('Sales Pivot'::$B$2=1,0,ROW()))";
    let mut rows = vec![["Group", "Cost"]];
    rows.extend([[group, "1"]; 1999]);
    let i = w.with_table("Long", &rows) + 1;
    w.act("add-pivot");
    w.pivot(|p| (p.rows[0].col, p.values[0].col) = (0, 1));
    w.act("add-chart");
    let size = |w: &Window| {
        let p = w.rt.state.project();
        (p.tables[i].rows, p.charts[0].range)
    };
    let before = size(&w);
    assert_eq!(before.0, 5);
    w.go(sales, 1, 1);
    w.keys("2\n");
    assert!(w.pivoted()[0][0].contains("2001 rows"), "{:?}", w.pivoted());
    assert_eq!(size(&w), before);
    w.go(sales, 1, 1);
    w.keys("1\n");
    assert_eq!((size(&w), w.pivoted().len()), (before, 5));
}

#[test]
fn a_pivot_table_that_could_not_be_shown_can_be_used_as_an_ordinary_table() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    w.go(orders, 3, 1);
    w.keys("='Orders Pivot'::B5\n");
    assert!(w.pivoted()[0][0].contains("its source reads it"));
    w.rt.update(|s, _| s.project_mut().selected = vec![orders]);
    w.act("delete");
    let shown = w.pivoted().concat();
    assert_eq!(shown.iter().filter(|text| !text.is_empty()).count(), 1);
    // What someone types there now is summed up again.
    for (col, row, text) in [(0, 0, "Kind"), (1, 0, "Cost"), (0, 1, "a"), (1, 1, "5")] {
        w.go(orders, col, row);
        w.keys(text);
        w.keys("\n");
    }
    w.act("add-pivot");
    assert_eq!(w.pivoted()[1], ["a", "5"]);
}
