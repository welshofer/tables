use super::*;

const INVOICE: usize = 1;

/// Starts a canvas from a template, as somebody who picks it.
fn started(w: &mut Window, template: usize) {
    w.choose("new-template");
    w.rt.click(&format!("template-{template}"));
}

fn mine(w: &mut Window) {
    w.choose("new-template");
    w.rt.click("my-templates");
}

#[cfg(unix)]
#[test]
fn cleared_customers_do_not_survive_as_missing_fields_of_a_second_pivot() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let rows = [
        ["Item", "Buyer", "Cost"],
        ["A", "Acme", "3"],
        ["A", "Bee", "4"],
    ];
    w.with_table("Orders", &rows);
    w.act("add-pivot");
    w.choose_group("pivot-add-cols", "1");
    w.act("add-pivot");
    assert!(w.pivoted()[0].iter().any(|field| field.contains("Acme")));
    w.choose("save-template");
    w.rt.click("template-confirm");
    let mut files = std::fs::read_dir(file.path().with_file_name("templates")).unwrap();
    let template = std::fs::read_to_string(files.next().unwrap().unwrap().path()).unwrap();
    assert!(!template.contains("Acme"));
    let copy = persistence::document::read(template.as_bytes()).unwrap();
    let pivot = copy.tables.last().unwrap().pivot.as_ref().unwrap();
    assert!(pivot.fields().all(|c| c < layout::MAX_TABLE_COLS));
}

#[test]
fn personal_invoices_keep_only_chosen_inputs_and_survive_removing_the_template() {
    use std::fs;
    let file = persistence_tests::Workspace::new();
    let folder = file.path().with_file_name("templates");
    let mut w = file.open();
    started(&mut w, INVOICE);
    w.choose("add-table");
    w.choose("add-image");
    let logo = std::path::PathBuf::from("tests/fixtures/image-turned.jpg");
    w.rt.resolve_file_dialog_files(Some(vec![logo])).unwrap();
    w.rt.frame(FRAME);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.hidden_rows.insert(2);
        t.sheet.enter(Pos::new(0, 2), "Private customer");
        t.sheet.set_note(Pos::new(0, 1), Some("Private note"));
        p.recalculate();
        google_tests::linked(p);
    });
    w.choose("save-template");
    w.rt.click("keep-all");
    w.press(Key::Escape);
    assert!(!folder.exists());
    w.choose("save-template");
    w.keys("Recurring");
    w.rt.click("template-input-1");
    w.rt.click("template-confirm");
    let entry = fs::read_dir(&folder).unwrap().next().unwrap().unwrap();
    let bytes = fs::read_to_string(entry.path()).unwrap();
    assert!(bytes.contains("Consulting") && bytes.contains("image-turned.jpg"));
    for absent in ["Private", "test-account", "sheet_id", "scripts", "google"] {
        assert!(!bytes.contains(absent), "{absent}");
    }
    let mut damaged: serde_json::Value = serde_json::from_str(&bytes).unwrap();
    damaged["images"] = serde_json::json!({});
    fs::write(entry.path(), damaged.to_string()).unwrap();
    mine(&mut w);
    w.rt.click("template-use-0");
    assert!(w.rt.state.templates.is_some());
    assert_eq!(w.rt.state.projects.len(), 2);
    fs::write(entry.path(), bytes).unwrap();
    drop(w);
    let mut w = file.open();
    mine(&mut w);
    w.rt.click("template-rename-0");
    w.keys("Monthly\n");
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().name, "Monthly");
    w.choose("undo");
    assert_eq!(w.rt.state.project().name, "Invoice");
    w.choose("redo");
    enter(&mut w, "A2", ["Design", "3", "20"]);
    assert_eq!(shown(&w, "D2 D5"), "$60.00|$60.00");
    mine(&mut w);
    w.rt.click("template-use-0");
    assert_eq!(w.rt.state.project().name, "Monthly 2");
    assert_eq!(shown(&w, "A1 A2 A3 B2 D5"), "Item|Consulting|||$0.00");
    mine(&mut w);
    w.rt.click("template-delete-0");
    drop(w);
    let mut w = file.open();
    mine(&mut w);
    assert!(w.rt.find("template-use-0").is_none());
    w.rt.click("templates-deleted");
    w.rt.click("template-recover-0");
    w.rt.click("templates-deleted");
    w.rt.click("template-delete-0");
    w.rt.click("templates-deleted");
    w.rt.click("template-purge-0");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    w.rt.click("template-confirm");
    assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
    drop(w);
    let w = file.open();
    let projects = &w.rt.state.projects;
    let source = &projects[1];
    assert!(source.google.is_some());
    assert_eq!(source.tables[0].sheet.input(B2), "4");
    assert_eq!(projects[2].tables[0].sheet.input(B2), "3");
    assert_eq!(shown(&w, "A2 D5"), "Consulting|$0.00");
    let mut ids = std::collections::HashSet::new();
    for p in &projects[1..] {
        assert!(ids.insert(p.id));
        assert!(p.tables.iter().all(|t| ids.insert(t.id)));
        assert!(p.charts.iter().all(|c| ids.insert(c.id)));
        assert_eq!(p.images().next(), source.images().next());
        if p.id != source.id {
            assert!(p.google.is_none() && p.tables.iter().all(|t| t.sheet_id.is_none()));
        }
    }
}

#[test]
fn template_names_never_overwrite_a_copy_and_damaged_files_do_not_open_partly() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    for _ in 0..2 {
        w.choose("save-template");
        w.keys("Saved\n");
    }
    assert!(w.rt.state.templates.is_some());
    w.press(Key::Escape);
    let mut files = std::fs::read_dir(file.path().with_file_name("templates")).unwrap();
    std::fs::write(files.next().unwrap().unwrap().path(), "{").unwrap();
    assert!(files.next().is_none());
    mine(&mut w);
    w.rt.click("template-use-0");
    assert!(w.rt.state.templates.is_some());
    assert_eq!(w.rt.state.projects.len(), 1);
    w.rt.click("templates-back");
    w.rt.click("template-0");
    assert_eq!(w.rt.state.project().name, "Budget");
}

fn shown(w: &Window, cells: &str) -> String {
    let p = w.rt.state.project();
    let show = |at: &str| p.results.display(0, hidden_tests::pos(at));
    cells.split(' ').map(show).collect::<Vec<_>>().join("|")
}

/// Types entries beside each other, beginning in this cell.
fn enter(w: &mut Window, cell: &str, entries: [&str; 3]) {
    w.rt.click(&format!("table-0-{cell}"));
    for entry in entries {
        w.keys(entry);
        w.press(Key::Tab);
    }
}

/// Selects rows by their headings, the first ones counting from 1.
fn rows(w: &mut Window, first: u32, last: u32) {
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.active = (0, Pos::new(0, first - 1));
        p.far = Some(Pos::new(p.tables[0].cols - 1, last - 1));
    });
}

#[test]
fn every_template_makes_a_canvas_that_works_undoes_and_opens_again() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    let names = [
        "Budget",
        "Invoice",
        "Checklist",
        "Planner",
        "Grades",
        "Trip",
        "Loan",
        "Inventory",
    ];
    for (i, name) in names.into_iter().enumerate() {
        started(&mut w, i);
        let p = w.rt.state.project();
        assert_eq!((&*p.name, p.active), (name, (0, Pos::new(0, 1))));
        assert_eq!(p.results.errors().count(), 0, "{name}");
        assert_eq!(p.charts.len(), usize::from(name != "Checklist"));
        let totals = p.tables[0].closing_row();
        assert_eq!(totals.is_some(), name != "Loan", "{name}");
    }
    assert_eq!(shown(&w, "B5 C5 D5"), "47|50|13");
    started(&mut w, INVOICE);
    assert_eq!(w.rt.state.project().name, "Invoice 2");
    w.act("undo");
    assert_eq!(w.rt.state.projects.len(), 1 + names.len());
    w.act("redo");
    assert_eq!(w.rt.state.project().name, "Invoice 2");
    assert_eq!(shown(&w, "D2 D5"), "$300.00|$355.00");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.projects.len(), 2 + names.len());
    assert_eq!(shown(&w, "D2 D5"), "$300.00|$355.00");
}

#[test]
fn loan_slider_updates_the_payment_interest_and_chart_in_one_step() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    started(&mut w, 6);
    let interest = |w: &Window| {
        let p = w.rt.state.project();
        p.results.value(0, Pos::new(1, 5)).as_num().unwrap()
    };
    let years = |w: &Window| charts::categories(w.rt.state.project(), 0);
    let original = interest(&w);
    assert_eq!(shown(&w, "B4 B5"), "30|$1,419.47");
    assert_eq!(years(&w).last().unwrap(), "Year 30");
    w.rt.click("table-0-B4");
    let [x, y, width, height] = w.rt.presented("slider-control").unwrap().0;
    let point = |year: f32| {
        let fraction = (year - 5.0) / 35.0;
        (x + 7.0 + (width - 14.0) * fraction, y + height / 2.0)
    };
    w.drag(point(30.0), point(15.0));
    assert_eq!(shown(&w, "B4 B5"), "15|$2,042.71");
    assert!(interest(&w) < original);
    assert_eq!(years(&w).last().unwrap(), "Year 15");
    w.shortcut('z');
    assert_eq!(shown(&w, "B4 B5"), "30|$1,419.47");
    w.rt.click("table-0-B4");
    w.press(Key::Enter);
    w.press(Key::Left);
    w.press(Key::Escape);
    assert_eq!(w.reads(0, "B4"), "29");
    w.rt.frame(1.0);
    w.wait_save();
    drop(w);
    let w = file.open();
    let p = w.rt.state.project();
    assert!(p.tables[0].sheet.style(Pos::new(1, 3)).control.is_some());
    let parts = files_tests::excel_parts(&xlsx::workbook(p).unwrap().0);
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    assert!(sheet.contains("<v>29</v>") && sheet.contains("PMT("));
}

#[test]
fn template_hints_follow_focus_and_hover_without_displacing_the_cards() {
    for (size, dark) in [((740.0, 440.0), true), ((1330.0, 740.0), false)] {
        let mut w = Window {
            rt: build().headless_runtime(size, Env::new(dark, 2.0)),
        };
        w.rt.set_system_increased_contrast(dark);
        w.rt.set_full_keyboard_access(false);
        w.rt.frame(FRAME);
        w.rt.update(|_, tx| tx.focus("insert", true));
        w.rt.frame(FRAME);
        w.choose("new-template");
        let cards = w.rt.presented("template-0").unwrap().0;
        let hint = |w: &Window, i: usize| {
            let all = w.rt.elements();
            let key = format!("template-{i}");
            let line = all
                .iter()
                .find(|e| e.key.as_deref() == Some("template-about"))
                .unwrap();
            let about = line.text.as_deref().unwrap();
            assert!(!about.is_empty() && !line.text_cut);
            let suffix = format!(". {about}.");
            assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, node)| {
                node.author_id() == Some(key.as_str())
                    && node.label().is_some_and(|label| label.ends_with(&suffix))
            }));
            assert_eq!(w.rt.presented("template-0").unwrap().0, cards);
        };
        for i in 0..8 {
            let key = format!("template-{i}");
            w.rt.update(|_, tx| {
                assert_eq!(tx.focused(), Some(key.as_str()));
                assert!(tx.focus_visible());
            });
            hint(&w, i);
            w.press(Key::Tab);
        }
        w.press(Key::Escape);
        w.rt.update(|_, tx| {
            assert_eq!((tx.focused(), tx.focus_visible()), (Some("insert"), true));
        });
        w.choose("new-template");
        let (x, y) = w.at("template-6");
        w.rt.pointer_move(x, y);
        w.rt.frame(FRAME);
        hint(&w, 6);
        w.rt.pointer_move(0.0, 0.0);
        w.rt.frame(FRAME);
        hint(&w, 0);
        w.rt.pointer_move(x, y);
        w.rt.frame(FRAME);
        hint(&w, 6);
        w.press(Key::Right);
        hint(&w, INVOICE);
        w.press(Key::Enter);
        assert_eq!(w.rt.state.project().name, "Invoice");
    }
}

#[test]
fn the_template_chooser_works_with_the_keyboard_and_leaves_things_alone_on_escape() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("7");
    w.choose("new-template");
    // What was being typed is entered first, as for a new canvas.
    let typed = |w: &Window| w.rt.state.projects[0].tables[0].sheet.input(B2).to_owned();
    assert_eq!(typed(&w), "7");
    assert!(!w.rt.state.available("add-table") && !w.rt.state.available("undo"));
    w.press(Key::Escape);
    assert!(w.rt.state.templates.is_none());
    assert_eq!(w.rt.state.projects.len(), 1);
    w.keys("8\n");
    assert_eq!(typed(&w), "8");
    w.choose("new-template");
    w.press(Key::Right);
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().name, "Invoice");
}

#[test]
fn deleting_all_rows_above_totals_leaves_an_empty_one_with_the_shared_formulas() {
    let mut w = Window::open();
    started(&mut w, INVOICE);
    rows(&mut w, 2, 4);
    w.act("delete-rows");
    let input = |w: &Window, at| {
        let table = &w.rt.state.project().tables[0];
        table.sheet.input(hidden_tests::pos(at)).to_owned()
    };
    assert_eq!(w.rt.state.project().tables[0].rows, 3);
    assert_eq!(shown(&w, "A2 B2 C2 D3"), "|||$0.00");
    assert_eq!(
        [input(&w, "D2"), input(&w, "D3")],
        ["=B2*C2", "=SUM(D2:D2)"]
    );
    assert!(!w.rt.state.project().charts[0].unlinked);
    // There is nothing left to delete.
    rows(&mut w, 2, 2);
    assert!(!w.rt.state.available("delete-rows"));
    enter(&mut w, "A2", ["Design", "2", "50"]);
    assert_eq!(shown(&w, "A2 D2 D3"), "Design|$100.00|$100.00");
    // Entries below it go on like it.
    w.rt.click("table-0-A2");
    w.act("row-below");
    enter(&mut w, "A3", ["Print", "1", "20"]);
    assert_eq!(shown(&w, "D3 D4"), "$20.00|$120.00");

    // One step takes all of a deletion back.
    let mut w = Window::open();
    started(&mut w, INVOICE);
    let before = w.rt.state.project().tables[0].clone();
    rows(&mut w, 2, 4);
    w.act("delete-rows");
    w.act("undo");
    assert!(before.same(&w.rt.state.project().tables[0]));
}

#[test]
fn totals_take_in_a_row_that_comes_above_the_first_one() {
    let mut w = Window::open();
    started(&mut w, INVOICE);
    // A total of the first row alone stays with that row.
    w.rt.click("table-0-B5");
    w.keys("=SUM(B2:C2)\n");
    rows(&mut w, 2, 2);
    w.act("row-above");
    enter(&mut w, "A2", ["Travel", "1", "100"]);
    assert_eq!(shown(&w, "D2 D6 B6"), "$100.00|$455.00|$79.00");
}
