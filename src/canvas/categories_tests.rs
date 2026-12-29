use super::categories::Show;
use super::*;
use rune::a11y::Action;
use serde_json::{Value as Json, json};

const ORDERS: [[&str; 5]; 8] = [
    ["Date", "Channel", "Product", "Amount", "Twice"],
    ["2025-01-06", "Online", "Lamp", "$10", "=D2*2"],
    ["2025-02-09", "Retail", "Chair", "$20", "=D3*2"],
    ["2025-01-17", "Online", "Desk", "$30", "=D4*2"],
    ["2025-02-03", "", "Chair", "$40", "=D5*2"],
    ["2025-03-11", "Events", "Chair", "$50", "=D6*2"],
    ["2025-01-20", "Retail", "Lamp", "$60", "=D7*2"],
    ["Total", "", "", "=SUM(D2:D7)", ""],
];
const CHANNEL: u32 = 1;
const AMOUNT: u32 = 3;

impl Window {
    /// The orders, with the channel of the second one selected.
    fn orders() -> Self {
        let mut w = Self::open();
        assert_eq!(w.with_table("Orders", &ORDERS), 2);
        w.go(2, CHANNEL, 2);
        w
    }

    fn by_channel() -> Self {
        let mut w = Self::orders();
        w.choose("add-category");
        w
    }

    fn orders_table(&self) -> &Table {
        &self.rt.state.project().tables[2]
    }

    /// What a column of the orders shows, from the first one to the total.
    fn in_column(&self, col: u32) -> Vec<String> {
        let p = self.rt.state.project();
        let rows = 1..p.tables[2].rows;
        rows.map(|row| p.results.display(2, Pos::new(col, row)))
            .collect()
    }

    /// The summary rows from the top down: a name, its rows and what is below the columns.
    fn groups(&self) -> Vec<String> {
        let groups = self.orders_table().heads().map(|(_, _, group)| {
            let sums: Vec<_> = group.sums.values().map(|sum| sum.shown.as_str()).collect();
            let mark = if group.collapsed { "▸" } else { "▾" };
            let deep = "  ".repeat(group.level);
            format!(
                "{deep}{mark}{} {} {}",
                group.name,
                group.count,
                sums.join(" ")
            )
        });
        groups.map(|line| line.trim_end().to_owned()).collect()
    }

    fn stands(&self) -> (u32, u32) {
        let at = self.rt.state.project().active.1;
        (at.col, at.row)
    }

    fn focus(&mut self) -> Option<String> {
        let mut key = None;
        self.rt
            .update(|_, tx| key = tx.focused().map(str::to_owned));
        key
    }
}

#[test]
fn rows_go_to_their_groups_in_one_step_and_formulas_and_the_selection_follow() {
    let mut w = Window::orders();
    w.with_table(
        "Readers",
        &[["=Orders::D5", "=SUM(Orders::D2:D7)", "=Orders::E3"]],
    );
    w.go(2, CHANNEL, 2);
    w.choose("add-category");
    let channels = ["Events", "Online", "Online", "Retail", "Retail", "", ""];
    assert_eq!(w.in_column(CHANNEL), channels);
    let amounts = [
        "$50.00", "$10.00", "$30.00", "$20.00", "$60.00", "$40.00", "$210.00",
    ];
    assert_eq!(w.in_column(AMOUNT), amounts);
    let readers = &w.rt.state.project().tables[3].sheet;
    let inputs = [0, 1, 2].map(|col| readers.input(Pos::new(col, 0)));
    assert_eq!(
        inputs,
        ["=Orders::D7", "=SUM(Orders::D2:D7)", "=Orders::E5"]
    );
    assert_eq!(w.orders_table().sheet.input(Pos::new(4, 1)), "=D2*2");
    // Retail was in row 3. The total stays outside, and blank values come last.
    assert_eq!(w.stands(), (CHANNEL, 4));
    let groups = [
        "▾Events 1 $50.00 $100.00",
        "▾Online 2 $40.00 $80.00",
        "▾Retail 2 $80.00 $160.00",
        "▾(Blank) 1 $40.00 $80.00",
    ];
    assert_eq!(w.groups(), groups);
    w.shortcut('z');
    assert_eq!(w.in_column(CHANNEL)[..3], ["Online", "Retail", "Online"]);
    assert!(w.groups().is_empty() && w.stands() == (CHANNEL, 2));
    w.choose("redo");
    assert_eq!(w.in_column(CHANNEL), channels);
    assert_eq!(w.groups(), groups);
}

#[test]
fn a_closing_total_becomes_the_footer_below_empty_rows_and_counts_what_goes_in_them() {
    let mut w = Window::open();
    let mut rows = ORDERS.to_vec();
    rows.extend([[""; 5]; 2]);
    w.with_table("Orders", &rows);
    w.with_table("Reader", &[["=Orders::D8"]]);
    w.go(2, CHANNEL, 7);
    w.choose("add-category");
    let total = |w: &Window| {
        let t = w.orders_table();
        let at = Pos::new(AMOUNT, t.rows - 1);
        (t.footer, t.sheet.input(at).to_owned())
    };
    assert_eq!(total(&w), (true, "=SUM(D2:D9)".into()));
    assert_eq!(
        (w.stands(), w.groups()[3].as_str()),
        ((CHANNEL, 9), "▾(Blank) 3 $40.00 $80.00")
    );
    let reader = &w.rt.state.project().tables[3].sheet;
    assert_eq!(reader.input(Pos::new(0, 0)), "=Orders::D10");
    w.go(2, AMOUNT, 7);
    w.keys("$1\n");
    w.go(2, CHANNEL, 7);
    w.keys("Phone\n");
    assert_eq!(
        (w.stands(), w.in_column(AMOUNT)[8].as_str()),
        ((CHANNEL, 4), "$211.00")
    );
    for _ in 0..3 {
        w.shortcut('z');
    }
    assert!(!w.orders_table().footer && w.in_column(AMOUNT)[6] == "$210.00");
    // One that is inserted later closes the table as well.
    w.go(2, AMOUNT, 7);
    w.press(Key::Backspace);
    w.go(2, CHANNEL, 7);
    w.press(Key::Backspace);
    w.go(2, 0, 7);
    w.press(Key::Backspace);
    w.go(2, CHANNEL, 2);
    w.choose("add-category");
    w.go(2, AMOUNT, 7);
    w.choose("total-sum");
    assert_eq!(total(&w), (true, "=SUM(D2:D9)".into()));
    assert_eq!(w.stands(), (AMOUNT, 9));
}

#[test]
fn an_entry_takes_its_row_and_the_selection_to_its_group() {
    let mut w = Window::by_channel();
    // From Retail to Online, where its group is collapsed.
    w.rt.click("table-2-group-1");
    w.rt.frame(FRAME);
    w.rt.click("table-2-B5");
    w.keys("Online\n");
    assert_eq!(
        w.in_column(CHANNEL)[..5],
        ["Events", "Online", "Online", "Online", "Retail"]
    );
    assert_eq!(w.stands(), (CHANNEL, 4));
    assert_eq!(w.groups()[1], "▾Online 3 $60.00 $120.00");
    w.shortcut('z');
    assert_eq!(
        w.groups()[1..3],
        ["▸Online 2 $40.00 $80.00", "▾Retail 2 $80.00 $160.00"]
    );
    assert_eq!(w.stands(), (CHANNEL, 4));
    // Tab goes on beside it. A new value begins a group.
    w.keys("Phone");
    w.press(Key::Tab);
    assert_eq!(w.in_column(CHANNEL)[3..6], ["Phone", "Retail", ""]);
    assert_eq!(w.stands(), (CHANNEL + 1, 4));
    // A cell under the pointer is selected wherever its row goes meanwhile.
    w.go(2, CHANNEL, 4);
    w.keys("Zoo");
    w.rt.click("table-2-D6");
    w.rt.frame(FRAME);
    assert_eq!(w.in_column(CHANNEL)[3..6], ["Retail", "Zoo", ""]);
    assert_eq!((w.stands(), w.rt.state.project().far), ((AMOUNT, 4), None));
    // So is the one that a command is about.
    w.go(2, CHANNEL, 5);
    w.keys("Events");
    w.choose("bold");
    let bold = |row: &u32| {
        let style = w.orders_table().sheet.style(Pos::new(CHANNEL, *row));
        style.bold
    };
    assert_eq!((0..8).filter(bold).collect::<Vec<_>>(), [2]);
}

#[test]
fn summary_rows_offer_what_their_columns_can_sum_up_and_follow_the_filter() {
    let mut w = Window::by_channel();
    let sums = |w: &Window| w.orders_table().categories.levels[0].sums.clone();
    assert_eq!(sums(&w).into_keys().collect::<Vec<_>>(), [AMOUNT, 4]);
    let space = Key::Text(" ".into());
    for (column, key, chosen, shown, numbers) in [
        ("D", None, "Average", "$20.00", true),
        ("D", Some(Key::Enter), "Maximum", "$30.00", true),
        ("C", Some(space), "Count", "2", false),
    ] {
        let own = format!("table-2-group-1-{column}");
        match key {
            Some(key) => {
                w.rt.update(|_, tx| tx.focus(own, true));
                w.press(key);
            }
            None => w.rt.click(&own),
        }
        w.rt.frame(FRAME);
        let menu = w.rt.popup_menu().unwrap();
        assert!(menu.find("none").unwrap().is_enabled() && menu.find("").is_none());
        for show in Show::ALL {
            let item = menu.find(show.name()).unwrap();
            assert_eq!(item.is_enabled(), numbers || show == Show::Count);
        }
        w.pick(chosen);
        w.rt.frame(FRAME);
        let col = crate::engine::refs::col_index(column).unwrap();
        let t = w.orders_table();
        let group = t.heads().find(|(_, n, _)| *n == 1).unwrap().2;
        assert_eq!(group.sums[&col].shown, shown, "{column} {chosen}");
    }
    // A sum of days says nothing.
    let p = w.rt.state.project();
    let offered = Show::ALL.map(|show| p.sums_up(2, 0, show));
    assert_eq!(offered, [false, false, true, true, true]);
    w.rt.update(|s, _| {
        let keep = filters::Keep::Values(["Chair".to_owned()].into());
        s.project_mut().keep_rows(2, 2, Some(keep));
    });
    w.rt.frame(FRAME);
    let names = |w: &Window| {
        let heads = w
            .orders_table()
            .heads()
            .map(|(_, _, g)| (g.name.clone(), g.count));
        heads.collect::<Vec<_>>()
    };
    let left = [("Events", 1), ("Retail", 1), ("(Blank)", 1)];
    assert_eq!(
        names(&w),
        left.map(|(name, count)| (name.to_owned(), count))
    );
    w.shortcut('z');
    assert_eq!(names(&w).len(), 4);
    w.shortcut('z');
    assert!(!sums(&w).contains_key(&2));
    // What a menu is about can change while it is open.
    w.rt.click("table-2-group-1-D");
    let turn = |c: &mut categories::Categories| c.levels[0].descending = true;
    w.rt.update(|s, _| s.project_mut().categorize(2, turn).unwrap());
    w.pick("Count");
    assert!(w.rt.state.notice.unwrap().contains("Choose again"));
    assert_eq!(sums(&w)[&AMOUNT], Show::Maximum);
}

#[test]
fn groups_collapse_with_the_mouse_the_keyboard_and_voiceover() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.with_table("Orders", &ORDERS);
    w.go(2, CHANNEL, 2);
    w.choose("add-category");
    let collapsed = |w: &Window| {
        let t = w.orders_table();
        let heads = t.heads().filter(|(_, _, group)| group.collapsed);
        heads
            .map(|(_, _, group)| group.name.clone())
            .collect::<Vec<_>>()
    };
    let said = |w: &mut Window, key: &str| {
        let tree = w.rt.accessibility_tree();
        let mut nodes = tree.nodes.iter();
        let node = &nodes.find(|(_, n)| n.author_id() == Some(key)).unwrap().1;
        (node.label().unwrap().to_owned(), node.is_expanded())
    };
    let tall = w.orders_table().size()[1];
    // Down from the row above goes to the summary row, and on from there.
    w.go(2, CHANNEL, 1);
    w.press(Key::Down);
    assert_eq!(w.focus().as_deref(), Some("table-2-group-1"));
    w.press(Key::Left);
    assert_eq!(collapsed(&w), ["Online"]);
    let online = said(&mut w, "table-2-group-1");
    assert_eq!(online, ("Online, 2 rows".into(), Some(false)));
    assert_eq!(w.orders_table().size()[1], tall - 68.0);
    w.press(Key::Down);
    assert_eq!(w.focus().as_deref(), Some("table-2-group-2"));
    w.press(Key::Up);
    w.press(Key::Up);
    assert_eq!((w.focus(), w.stands()), (None, (CHANNEL, 1)));
    // Totals go on counting the rows, but nothing done to a selection reaches them.
    assert_eq!(w.in_column(AMOUNT)[6], "$210.00");
    let clip = rune::clipboard::memory();
    w.rt.use_clipboard(&clip);
    w.drag(w.at("table-2-D2"), w.at("table-2-D6"));
    w.shortcut('c');
    assert_eq!(clip.text().unwrap().as_str(), "$50.00\n$20.00\n$60.00");
    w.choose("collapse-groups");
    assert_eq!(collapsed(&w).len(), 4);
    assert_eq!(w.stands(), (AMOUNT, 0));
    // The mouse, with Option for all of them, and VoiceOver.
    w.hold_mods(Mods::ALT);
    w.rt.click("table-2-group-3");
    w.hold_mods(Mods::NONE);
    w.rt.frame(FRAME);
    assert!(collapsed(&w).is_empty());
    assert!(w.rt.accessibility_action("table-2-group-2", Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(collapsed(&w), ["Retail"]);
    drop(w);
    let mut w = file.open();
    assert_eq!(collapsed(&w), ["Retail"]);
    assert_eq!(w.groups()[2], "▸Retail 2 $80.00 $160.00");
    // Meanwhile someone was typing a name.
    w.rt.update(|s, tx| s.rename(Rename::Table(2), tx));
    w.keys("Sales");
    w.rt.click("table-2-group-2");
    assert!(collapsed(&w).is_empty());
    assert_eq!(w.orders_table().name, "Sales");
}

#[test]
fn positions_and_drags_know_the_room_of_summary_rows() {
    let mut w = Window::by_channel();
    w.rt.update(|s, _| _ = s.project_mut().tables[2].heights.insert(3, 60.0));
    w.go(2, 2, 1);
    w.choose("add-category");
    w.rt.click("table-2-group-0");
    w.rt.frame(FRAME);
    // Events is collapsed with what is in it. Each other group has a second row for its product.
    let t = w.orders_table();
    let mut bottom = 0.0;
    for (part, top, height) in t.parts() {
        assert_eq!(top, bottom);
        bottom = top + height;
        if let categories::Part::Row(row) = part {
            assert_eq!((t.y(row), t.bottom(row)), (top, bottom));
            assert_eq!([top, bottom - 0.1].map(|y| t.row_at(y)), [row; 2]);
        }
    }
    assert_eq!(bottom, t.y(t.rows));
    assert_eq!((t.heads().count(), t.row_visible(1)), (9, false));
    // Between two rows, the nearer one counts.
    let [last, next] = [2, 3].map(|row| t.row_at(t.bottom(row) + 1.0));
    assert_eq!((last, next), (2, 3));
    assert_eq!(t.row_at(t.y(3) - 1.0), 3);
    // Over a summary row the selection goes on.
    w.drag(w.at("table-2-C3"), w.at("table-2-D6"));
    let p = w.rt.state.project();
    assert_eq!((w.stands(), p.far), ((2, 2), Some(Pos::new(3, 5))));
    // The height went to its place with the desk, and its divider is where the row ends.
    assert_eq!(w.orders_table().heights, [(2, 60.0)].into());
    w.go(2, 0, 2);
    let (x, y) = w.at("table-2-row-2");
    w.drag((x - 10.0, y + 30.0), (x - 10.0, y + 50.0));
    assert_eq!(w.orders_table().heights, [(2, 80.0)].into());
}

#[test]
fn rows_dropped_on_another_group_take_its_values_and_new_ones_have_those_beside_them() {
    let mut w = Window::by_channel();
    w.go(2, 0, 1);
    w.rt.click("table-2-row-1");
    let (from, to) = (w.at("table-2-row-1"), w.at("table-2-row-5"));
    w.drag(from, (to.0, to.1 - 9.0));
    let channels = ["Online", "Online", "Retail", "Retail", "Retail", ""];
    assert_eq!(w.in_column(CHANNEL)[..6], channels);
    assert_eq!(w.in_column(AMOUNT)[2..5], ["$20.00", "$50.00", "$60.00"]);
    assert_eq!(w.stands().1, 4);
    // On its way up a row first passes the summary row, and then the last one above it.
    w.rt.click("table-2-row-3");
    w.choose("move-rows-up");
    assert_eq!(w.in_column(CHANNEL)[1..4], ["Online", "Online", "Retail"]);
    assert_eq!(w.in_column(AMOUNT)[2], "$20.00");
    w.choose("move-rows-up");
    assert_eq!(w.in_column(AMOUNT)[1..3], ["$20.00", "$30.00"]);
    for _ in 0..3 {
        w.shortcut('z');
    }
    assert_eq!(w.in_column(CHANNEL)[0], "Events");
    // A new row begins in the group of the selected one, with the formulas of the rows there.
    w.go(2, CHANNEL, 3);
    w.choose("row-below");
    assert_eq!(
        w.in_column(CHANNEL)[1..5],
        ["Online", "Online", "Online", "Retail"]
    );
    assert_eq!(w.orders_table().sheet.input(Pos::new(4, 4)), "=D5*2");
    w.shortcut('z');
    // One at the end has no value yet.
    w.rt.click("table-2-group-2");
    w.rt.frame(FRAME);
    w.rt.click("table-2-row-3");
    w.drag(w.at("table-2-row-3"), w.at("table-2-row-6"));
    w.go(2, CHANNEL, 3);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(4, 6)));
    w.rt.update(|s, tx| s.act("delete-rows", tx));
    let refused = w.rt.state.notice.unwrap();
    assert!(refused.starts_with("Expand the groups"), "{refused}");
}

#[test]
fn sorting_stays_inside_groups_and_a_category_column_turns_them() {
    let mut w = Window::by_channel();
    w.go(2, AMOUNT, 1);
    w.choose("sort-down");
    let amounts = ["$50.00", "$30.00", "$10.00", "$60.00", "$20.00", "$40.00"];
    assert_eq!(w.in_column(AMOUNT)[..6], amounts);
    w.go(2, CHANNEL, 1);
    w.choose("sort-down");
    let channels = ["Retail", "Retail", "Online", "Online", "Events", "", ""];
    assert_eq!(w.in_column(CHANNEL), channels);
    assert_eq!(w.in_column(AMOUNT)[..2], ["$60.00", "$20.00"]);
    w.shortcut('z');
    assert_eq!(w.in_column(AMOUNT)[..6], amounts);
}

#[test]
fn dates_are_grouped_by_the_span_someone_chooses_and_levels_go_with_their_columns() {
    let mut w = Window::orders();
    w.go(2, 0, 1);
    w.choose("category-more");
    let choose = |w: &mut Window, key: &str, id: &str| {
        w.rt.click(key);
        w.rt.frame(FRAME);
        w.pick(id);
        w.rt.frame(FRAME);
    };
    choose(&mut w, "category-add", "0");
    choose(&mut w, "category-every-0", "Month");
    let months = [
        "▾January 2025 3 $100.00 $200.00",
        "▾February 2025 2 $60.00 $120.00",
    ];
    assert_eq!(w.groups()[..2], months);
    w.rt.click("category-way-0");
    w.rt.frame(FRAME);
    assert_eq!(w.groups()[2], months[0]);
    choose(&mut w, "category-every-0", "Quarter");
    assert_eq!(w.groups(), ["▾Q1 2025 6 $210.00 $420.00"]);
    choose(&mut w, "category-every-0", "Month");
    choose(&mut w, "category-add", "1");
    let two = [
        "▾January 2025 3 $100.00 $200.00",
        "  ▾Online 2 $40.00 $80.00",
    ];
    assert_eq!(w.groups()[5..7], two);
    choose(&mut w, "category-add", "2");
    assert_eq!(w.orders_table().categories.levels.len(), 3);
    w.rt.click("category-add");
    assert_eq!(w.orders_table().categories.levels.len(), 3);
    w.rt.click("category-remove-2");
    // Turned off, nothing is lost.
    w.rt.click("category-on");
    w.rt.frame(FRAME);
    assert!(w.groups().is_empty());
    w.rt.click("category-on");
    w.rt.frame(FRAME);
    assert_eq!(w.groups()[5..7], two);
    // A column takes its category along, and it is gone with its column.
    w.rt.click("table-2-col-1");
    w.choose("move-cols-right");
    let columns = |w: &Window| {
        let levels = w.orders_table().categories.levels.iter();
        levels.map(|level| level.col).collect::<Vec<_>>()
    };
    assert_eq!(columns(&w), [0, 2]);
    w.go(2, 1, 0);
    w.choose("col-left");
    assert_eq!(columns(&w), [0, 3]);
    w.rt.click("table-2-col-0");
    w.choose("delete-cols");
    assert_eq!(columns(&w), [2]);
    assert_eq!(w.orders_table().heads().count(), 4);
}

#[test]
fn categories_are_saved_older_files_open_and_damaged_ones_lose_only_them() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.with_table("Orders", &ORDERS);
    w.go(2, CHANNEL, 2);
    w.choose("add-category");
    w.rt.click("table-2-group-1-C");
    w.rt.frame(FRAME);
    w.pick("Count");
    w.choose("categories");
    drop(w);
    let w = file.open();
    assert!(w.groups().is_empty() && w.orders_table().categories.levels.len() == 1);
    drop(w);
    let saved = std::fs::read(file.path()).unwrap();
    let mut saved: Json = serde_json::from_slice(&saved).unwrap();
    let path = "/projects/0/tables/2/categories";
    let level = |col: u32| json!({"col": col, "descending": false, "every": "hour", "sums": {"9": "count"}});
    for (categories, columns) in [
        (json!({"levels": [level(1), level(1), level(77)]}), vec![1]),
        (json!({"levels": "none"}), vec![]),
    ] {
        *saved.pointer_mut(path).unwrap() = categories;
        std::fs::write(file.path(), saved.to_string()).unwrap();
        let w = file.open();
        let t = w.orders_table();
        let levels = t.categories.levels.iter().map(|level| level.col);
        assert_eq!(levels.collect::<Vec<_>>(), columns);
        assert_eq!(t.heads().count(), 4 * columns.len());
        assert_eq!(w.in_column(CHANNEL)[0], "Events");
        w.rt.state.agent_state_valid().unwrap();
    }
    let tables = saved["projects"][0]["tables"].as_array_mut().unwrap();
    tables[2].as_object_mut().unwrap().remove("categories");
    saved["version"] = (persistence::VERSION - 1).into();
    std::fs::write(file.path(), saved.to_string()).unwrap();
    let mut w = file.open();
    assert!(w.orders_table().categories.is_empty());
    w.go(2, CHANNEL, 2);
    w.choose("add-category");
    assert_eq!(w.groups().len(), 4);
}

#[test]
fn what_would_tear_a_range_apart_is_refused_or_leaves_a_row_where_it_is() {
    let mut w = Window::orders();
    w.with_table("First", &[["=SUM(Orders::D2:D3)"]]);
    w.go(2, CHANNEL, 2);
    w.rt.update(|s, tx| s.act("add-category", tx));
    w.rt.frame(FRAME);
    let notice = |w: &Window| w.rt.state.notice.unwrap_or_default();
    assert!(
        notice(&w).contains("a range that a formula uses"),
        "{}",
        notice(&w)
    );
    assert!(w.orders_table().categories.is_empty());
    assert_eq!(w.in_column(CHANNEL)[..2], ["Online", "Retail"]);
    assert_eq!(
        w.rt.state.history.title(false).as_deref(),
        Some("Undo Add Table")
    );
    w.shortcut('z');
    w.choose("add-category");
    // Both rows of Online are in this range now.
    w.with_table("First", &[["=SUM(Orders::D3:D4)"]]);
    w.go(2, CHANNEL, 2);
    w.keys("Zoo\n");
    assert!(
        notice(&w).contains("a range that a formula uses"),
        "{}",
        notice(&w)
    );
    assert_eq!(
        w.groups()[1..3],
        ["▾Zoo 1 $10.00 $20.00", "▾Online 1 $30.00 $60.00"]
    );
    // Nobody hears it twice, and the row goes on its way once it can.
    w.rt.click("table-2-C2");
    w.keys("Shelf\n");
    assert_eq!(notice(&w), "");
    w.go(3, 0, 0);
    w.press(Key::Backspace);
    assert_eq!(w.in_column(CHANNEL)[3..5], ["Retail", "Zoo"]);
    // Rows that only change places inside a range are no reason to stay.
    w.with_table("Second", &[["=SUM(Orders::D4:D6)"]]);
    w.go(2, CHANNEL, 3);
    w.keys("Zulu\n");
    assert_eq!(w.in_column(CHANNEL)[2..5], ["Retail", "Zoo", "Zulu"]);
}

#[test]
fn locked_pivot_and_linked_tables_stay_as_they_are() {
    let mut w = Window::by_channel();
    w.choose("lock");
    let groups = w.groups();
    w.rt.click("table-2-group-0");
    w.rt.click("table-2-group-0-D");
    w.rt.frame(FRAME);
    assert_eq!(
        (w.groups(), w.rt.state.notice),
        (groups, Some(locks::LOCKED))
    );
    assert!(!w.rt.state.available("collapse-groups"));
    w.choose("unlock");
    w.choose("add-pivot");
    w.rt.update(|s, _| s.project_mut().selected.clear());
    w.go(3, 0, 1);
    assert!(!w.rt.state.available("add-category") && !w.rt.state.available("category-more"));
    // Rows of a canvas in Google can't move, whoever wants them to.
    let mut w = Window::orders();
    let link = json!({"spreadsheet_id": "test", "account_id": "test", "last_seen_version": null,
        "baseline": null});
    let p = w.rt.state.project_mut();
    p.google = Some(serde_json::from_value(link).unwrap());
    p.tables[2].sheet_id = Some(7);
    let before = w.in_column(CHANNEL);
    let group = json!({"table": "Orders", "by": [{"column": "B"}]});
    let batch = json!({"calls": [{"tool": "group_table", "arguments": group}]});
    for (tool, args) in [("group_table", &group), ("edit", &batch)] {
        let error = w.agent(tool, args.clone()).unwrap_err();
        assert!(error.contains(categories::LINKED), "{tool}: {error}");
    }
    #[cfg(target_os = "macos")]
    for run in [&["run", "--eval"][..], &["run", "--one-step", "--eval"]] {
        let source = format!("tool('group_table', {group});");
        let (_, error) = w.cli(&[run, &[&source]].concat(), None).unwrap_err();
        assert!(error.contains(categories::LINKED), "{error}");
    }
    assert_eq!(w.in_column(CHANNEL), before);
    assert!(w.orders_table().categories.is_empty());
}

#[test]
fn exports_have_every_row_and_paper_has_the_summary_rows() {
    let mut w = Window::by_channel();
    w.rt.click("table-2-group-1");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    let csv = p.table_text(2, ',');
    assert_eq!(csv.lines().count(), 8);
    assert!(
        csv.lines().nth(2).unwrap().contains("Online,Lamp,$10.00"),
        "{csv}"
    );
    let (bytes, _) = xlsx::workbook(p).unwrap();
    let sheet = String::from_utf8_lossy(&bytes).into_owned();
    assert!(!sheet.contains("hidden=\"1\"") && !sheet.contains("Online (2)"));
    #[cfg(target_os = "macos")]
    {
        let options = rune::PrintOptions::new();
        let plan = printing::pages(p, &options, true).unwrap();
        let texts = |page: &Json| {
            let ops = page["body"].as_array().unwrap().iter();
            let texts = ops.filter(|op| op["table"] == 2 && op["text"] != "");
            texts
                .map(|op| op["text"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let all: Vec<_> = plan["pages"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(texts)
            .collect();
        let at = all.iter().position(|text| text == "Online (2)").unwrap();
        // It is collapsed, so the next group comes at once.
        assert_eq!(
            all[at..at + 4],
            ["Online (2)", "$40.00", "$80.00", "Retail (2)"]
        );
        assert!(!all.contains(&"Desk".to_owned()));
    }
}

#[test]
fn agents_group_rows_read_the_groups_and_learn_where_rows_went() {
    let mut w = Window::orders();
    let by = json!([
        {"column": "Channel", "descending": true, "summaries": {"Amount": "average", "C": "count"}},
        {"column": "A", "every": "month"}
    ]);
    let args =
        json!({"table": "Orders", "by": by, "collapsed": [["Retail"], ["online", "January 2025"]]});
    let reply = w.agent("group_table", args).unwrap();
    assert_eq!(reply["visible_rows"], json!([1, 6, 7, 8]));
    let read = w
        .agent("read_table", json!({"table": "Orders", "range": "A2:B4"}))
        .unwrap();
    assert_eq!(read["rows"][0], json!(["Jan 20, 2025", "Retail"]));
    #[cfg(unix)]
    {
        let mut wrong = read.clone();
        wrong["categories"]["groups"][0]["rows"] = json!(4);
        assert!(agent_tests::as_described(&w, "read_table", &read));
        assert!(!agent_tests::as_described(&w, "read_table", &wrong));
    }
    let categories = &read["categories"];
    let summaries = json!({"C": "count", "D": "average"});
    assert_eq!(categories["by"][0]["summaries"], summaries);
    assert_eq!(categories["by"][1]["every"], "month");
    let groups = categories["groups"].as_array().unwrap();
    let online = json!({"name": ["Online"], "rows": "4:5", "count": 2, "collapsed": false,
        "summaries": {"C": "2", "D": "$20.00"}});
    assert_eq!((groups.len(), &groups[3]), (5, &online));
    assert_eq!(
        w.rt.state.history.title(false).as_deref(),
        Some("Undo Changes by Claude")
    );
    // What it writes goes to its group, and it hears where that is. Nothing opens for it.
    let row = json!([["2025-03-01", "Retail", "Sofa", "$70"]]);
    let added = w
        .agent("add_rows", json!({"table": "Orders", "rows": row}))
        .unwrap();
    assert_eq!(
        (&added["range"], &added["moved_rows"]),
        (
            &json!("A4:D4"),
            &json!({"4": 5, "5": 6, "6": 7, "7": 8, "8": 4})
        )
    );
    w.shortcut('z');
    let args = json!({"table": "Orders", "start": "B7", "rows": [["Online"]]});
    let wrote = w.agent("write_cells", args).unwrap();
    assert_eq!(
        (&wrote["range"], &wrote["moved_rows"]),
        (&json!("B6"), &json!({"6": 7, "7": 6}))
    );
    let batch = json!({"calls": [
        {"tool": "write_cells", "arguments": {"table": "Orders", "start": "B7", "rows": [["Retail"]]}},
        {"tool": "write_cells", "arguments": {"table": "Orders", "start": "C7", "rows": [["Bed"]]}}
    ]});
    let done = w.agent("edit", batch).unwrap();
    assert_eq!(
        done["moved_rows"],
        json!({"Orders": {"4": 5, "5": 6, "6": 7, "7": 4}})
    );
    assert_eq!(w.in_column(2)[2], "Bed");
    let gone = w
        .agent("group_table", json!({"table": "Orders", "by": []}))
        .unwrap();
    assert_eq!(gone["categories"], Json::Null);
    let error = w
        .agent("group_table", json!({"table": "Orders", "on": true}))
        .unwrap_err();
    assert!(error.contains("no categories"), "{error}");
    let args = json!({"table": "Orders", "by": [{"column": "B"}], "collapsed": [["Nobody"]]});
    let error = w.agent("group_table", args).unwrap_err();
    assert!(
        error.contains("[\"Nobody\"]") && error.contains("[\"Online\"]"),
        "{error}"
    );
}

#[test]
fn a_long_table_draws_only_what_is_near_the_window_and_pins_its_header() {
    let mut w = Window::open();
    let rows: Vec<_> = (0..2_000)
        .map(|n| [format!("Team {}", n % 40), format!("${n}")])
        .collect();
    let rows = std::iter::once(["Team".to_owned(), "Amount".to_owned()]).chain(rows);
    let rows: Vec<_> = rows.collect();
    let cells: Vec<_> = rows.iter().map(|[a, b]| [a.as_str(), b.as_str()]).collect();
    w.with_table("Long", &cells);
    w.go(2, 0, 1);
    w.choose("freeze-row");
    w.choose("add-category");
    w.rt.click("table-2-group-0");
    w.rt.frame(FRAME);
    w.go(2, 0, 1_000);
    let p = w.rt.state.project();
    let t = &p.tables[2];
    assert_eq!(
        (t.heads().count(), t.row_visible(50), t.row_visible(51)),
        (40, false, true)
    );
    // Each cell is where the rows and the summary rows above it put it.
    let from_header = w.at("table-2-A1001").1 - w.at("table-2-A1").1;
    assert_eq!(from_header, t.y(1_000) - t.pinned(p.pan.get())[1]);
    let (_, n, _) = t.heads().find(|(row, ..)| *row == 1_001).unwrap();
    let below = w.at(&format!("table-2-group-{n}")).1 - w.at("table-2-A1001").1;
    assert_eq!(below, view::CELL_H);
    let drawn = w.rt.elements();
    let drawn = drawn.iter().filter_map(|e| e.key.as_deref());
    let drawn = drawn.filter(|key| key.starts_with("table-2-")).count();
    assert!(drawn < 400, "{drawn}");
}

#[cfg(target_os = "macos")]
#[test]
fn a_script_finds_its_rows_where_they_were_until_it_is_done() {
    let mut w = Window::by_channel();
    w.with_table("Reader", &[["=SUM(Orders::D3:D5)"]]);
    let before = w.in_column(AMOUNT);
    let source = "const t = canvas.table('Orders');
        t.cell('B6').value = 'Online';
        const bench = {table: 'Orders', start: 'C6', rows: [['Bench']]};
        tool('edit', {calls: [{tool: 'write_cells', arguments: bench}]});
        t.cell('D6').value = 5;";
    w.cli(&["run", "--one-step", "--eval", source], None)
        .unwrap();
    let channels = ["Events", "Online", "Online", "Online", "Retail"];
    assert_eq!(w.in_column(CHANNEL)[..5], channels);
    let amounts = ["$50.00", "$10.00", "$30.00", "$5.00", "$20.00"];
    assert_eq!(w.in_column(AMOUNT)[..5], amounts);
    assert_eq!(w.in_column(2)[3], "Bench");
    // It is still known which row the script changed.
    assert_eq!(w.input(3, 0, 0), "=SUM(Orders::D3:D6)");
    w.shortcut('z');
    assert_eq!(w.in_column(AMOUNT), before);
}

#[cfg(target_os = "macos")]
#[test]
fn commands_in_terminal_find_a_row_where_it_was_until_they_pause() {
    let mut w = Window::by_channel();
    let source = "const t = canvas.table('Orders');
        t.cell('B6').value = 'Online';
        t.cell('D6').value = 5;";
    w.cli(&["run", "--eval", source], None).unwrap();
    assert_eq!(w.in_column(CHANNEL)[4], "Online");
    assert_eq!(w.in_column(AMOUNT)[4], "$5.00");
    w.rt.frame(1.0);
    assert_eq!(w.in_column(AMOUNT)[4], "$5.00");
    w.rt.frame(1.5);
    assert_eq!(
        w.in_column(CHANNEL)[..4],
        ["Events", "Online", "Online", "Online"]
    );
    assert_eq!(w.in_column(AMOUNT)[3], "$5.00");
}

const CALLS: [[&str; 2]; 7] = [
    ["Channel", "Amount"],
    ["Online", "$10"],
    ["Online", "$30"],
    ["Phone", "$20"],
    ["Retail", "$60"],
    ["Retail", "$70"],
    ["", ""],
];

#[test]
fn only_rows_that_changed_their_group_join_a_range() {
    let grouped = |sum: &str| {
        let mut w = Window::open();
        w.with_table("Orders", &CALLS);
        w.with_table("Reader", &[[sum]]);
        w.go(2, 0, 1);
        w.choose("add-category");
        w
    };
    let notice = |w: &Window| w.rt.state.notice.unwrap_or_default();
    // The call from Phone comes between the two others, but it isn't one of them.
    for what in ["a formula", "a chart", "a highlighting rule"] {
        let mut w = grouped("=SUM(Orders::B2:B3)");
        let two = Rect::new(Pos::new(1, 1), Pos::new(1, 2));
        w.rt.update(|s, _| {
            let p = s.project_mut();
            match what {
                "a formula" => return,
                "a chart" => p.charts.push(charts::Chart::new(2, two, [1800.0, 0.0])),
                _ => p.tables[2].rules.push(rules::Rule {
                    area: [1, 1, 1, 2],
                    test: rules::Test::More,
                    values: vec!["5".into()],
                    fill: None,
                    color: None,
                    bold: true,
                }),
            }
            p.tables[3].sheet.enter(Pos::new(0, 0), "");
            p.recalculate();
        });
        w.go(2, 0, 2);
        w.keys("Retail\n");
        let p = w.rt.state.project();
        assert!(notice(&w).contains(what), "{what}: {}", notice(&w));
        let channels = ["Online", "Retail", "Phone", "Retail"];
        assert_eq!(w.in_column(0)[..4], channels, "{what}");
        assert!(p.charts.iter().all(|chart| chart.range == two));
        assert!(p.tables[2].rules.iter().all(|r| r.area == [1, 1, 1, 2]));
    }
    let mut w = grouped("=SUM(Orders::B2:B3)");
    w.go(2, 0, 2);
    w.keys("Retail\n");
    assert_eq!(w.input(3, 0, 0), "=SUM(Orders::B2:B3)");
    // No other row waits for it. A new one joins the range where it comes to lie between.
    w.rt.state.notice = None;
    w.go(2, 0, 6);
    w.keys("Online\n");
    assert_eq!(w.in_column(0)[..4], ["Online", "Online", "Retail", "Phone"]);
    assert_eq!(w.input(3, 0, 0), "=SUM(Orders::B2:B4)");
    assert_eq!(notice(&w), "");
    // Its group collapses like any other, and lets go of the selection.
    w.go(2, 0, 3);
    w.rt.click("table-2-group-1");
    w.rt.frame(FRAME);
    assert_eq!(w.groups()[1], "▸Retail 1 $30.00");
    assert_eq!(w.stands(), (0, 2));
    w.go(3, 0, 0);
    w.press(Key::Backspace);
    assert_eq!(w.in_column(0)[..4], ["Online", "Online", "Phone", "Retail"]);
    // An agent hears why its row stays.
    let mut w = grouped("=SUM(Orders::B2:B3)");
    let args = json!({"table": "Orders", "start": "A3", "rows": [["Retail"]]});
    let wrote = w.agent("write_cells", args).unwrap();
    let why = wrote["rows_stay"].as_str().unwrap();
    assert!(why.contains("a formula") && wrote.get("moved_rows").is_none());
    // Several at once do the same.
    let mut w = grouped("=SUM(Orders::B2:B4)");
    let clip = rune::clipboard::memory();
    w.rt.use_clipboard(&clip);
    clip.set_text("Online\nOnline");
    w.go(2, 0, 4);
    w.shortcut('v');
    w.rt.frame(FRAME);
    assert_eq!(w.in_column(0)[2..5], ["Online", "Online", "Phone"]);
    assert_eq!(w.input(3, 0, 0), "=SUM(Orders::B2:B6)");
}

#[test]
fn rows_typed_one_after_the_other_replace_nothing_when_they_go_to_their_groups() {
    let orders = [
        ["Date", "Channel", "Amount"],
        ["4/1", "Online", "$10"],
        ["4/2", "Retail", "$20"],
        ["", "", ""],
        ["Total", "", "=SUM(C2:C4)"],
    ];
    let grouped = |rows: usize| {
        let mut w = Window::open();
        w.with_table("Orders", &orders[..rows]);
        w.go(2, 1, 1);
        w.choose("add-category");
        w
    };
    for (rows, end) in [(4, Key::Enter), (4, Key::Tab), (5, Key::Enter)] {
        let mut w = grouped(rows);
        w.go(2, 0, 3);
        for order in [["4/3", "Online", "$30"], ["4/4", "Retail", "$40"]] {
            w.keys(order[0]);
            w.press(Key::Tab);
            w.keys(order[1]);
            w.press(Key::Tab);
            w.keys(order[2]);
            w.press(end.clone());
        }
        let dates = ["4/1", "4/3", "4/2", "4/4", ""];
        assert_eq!(w.in_column(0)[..5], dates, "{rows} {end:?}");
        let amounts = ["$10.00", "$30.00", "$20.00", "$40.00", ""];
        assert_eq!(w.in_column(2)[..5], amounts);
        assert!(rows == 4 || w.in_column(2)[5] == "$100.00");
        assert_eq!(w.stands(), (0, 5));
        // The row for the next one belongs to the entry before it.
        for _ in 0..6 {
            w.shortcut('z');
        }
        assert_eq!(w.orders_table().rows as usize, rows);
    }
    let mut w = grouped(4);
    w.go(2, 0, 3);
    w.keys("4/3");
    w.press(Key::Right);
    w.keys("Online");
    w.press(Key::Right);
    w.keys("$30\n");
    assert_eq!(w.stands(), (2, 4));
    // A list of channels goes on below as well.
    let mut w = grouped(4);
    w.go(2, 1, 3);
    w.keys("Online\nRetail\nPhone\n");
    let channels = ["Online", "Online", "Phone", "Retail", "Retail", ""];
    assert_eq!(w.in_column(1), channels);
    // Who changes a row that was there stays in it.
    w.go(2, 1, 1);
    w.keys("Zoo");
    w.press(Key::Tab);
    w.keys("$11");
    w.press(Key::Tab);
    assert_eq!((w.stands(), w.in_column(2)[4].as_str()), ((2, 5), "$11.00"));
}

#[test]
fn replacing_one_by_one_reaches_each_row_once_wherever_it_goes() {
    for grouped in [true, false] {
        let mut w = Window::orders();
        if grouped {
            w.go(2, 2, 1);
            w.choose("add-category");
        }
        w.rt.update(|s, tx| s.act("find-replace", tx));
        w.rt.frame(FRAME);
        w.keys("chair\n");
        w.rt.click("find-replacement");
        // It comes after the lamps then, and has the word again.
        w.keys("Office Chair");
        for _ in 0..5 {
            w.rt.click("replace-one");
            w.rt.frame(FRAME);
        }
        let products = w.in_column(2);
        let named = |name: &str| products.iter().filter(|product| *product == name).count();
        assert_eq!(
            (named("Office Chair"), named("Chair")),
            (3, 0),
            "{products:?}"
        );
        let said = w.rt.state.said.as_ref().unwrap();
        assert_eq!(said.message, "Every match has been replaced.");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn no_page_cuts_a_summary_row_or_ends_with_that_of_an_expanded_group() {
    let mut w = Window::open();
    let teams = (0..90).map(|n| [format!("Team {n:02}"), format!("${n}")]);
    let rows = std::iter::once(["Team".to_owned(), "Amount".to_owned()]).chain(teams);
    let rows: Vec<_> = rows.collect();
    let cells: Vec<_> = rows.iter().map(|[a, b]| [a.as_str(), b.as_str()]).collect();
    w.with_table("Teams", &cells);
    w.go(2, 0, 1);
    w.choose("add-category");
    for collapsed in [false, true] {
        if collapsed {
            w.choose("collapse-groups");
        }
        let p = w.rt.state.project();
        let plan = printing::pages(p, &rune::PrintOptions::new(), true).unwrap();
        let mut summaries = 0;
        for page in plan["pages"].as_array().unwrap() {
            let [top, height] = [1, 3].map(|n| page["clip"][n].as_f64().unwrap());
            let mut last = "";
            for op in page["body"].as_array().unwrap() {
                let text = op["text"].as_str().unwrap();
                if op["table"] != 2 || !text.starts_with("Team") {
                    continue;
                }
                let [y, h] = [1, 3].map(|n| op["r"][n].as_f64().unwrap());
                let whole = y > top - 0.01 && y + h < top + height + 0.01;
                assert!(whole, "{collapsed} {text}");
                summaries += usize::from(text.ends_with(')'));
                last = text;
            }
            assert_eq!(last.ends_with(')'), collapsed, "{last}");
        }
        assert_eq!(summaries, 90);
    }
}
