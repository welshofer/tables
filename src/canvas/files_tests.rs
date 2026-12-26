use super::*;
use crate::engine::Value;
use std::path::PathBuf;

const B3: Pos = Pos::new(1, 2);

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("tables-files-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

fn said(w: &Window) -> &str {
    w.rt.state.said.as_ref().map_or("", |said| &said.message)
}

#[test]
fn chosen_files_become_tables_in_one_step_and_a_bad_one_is_named() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-A1");
    w.rt.update(|s, tx| s.act("import", tx));
    w.rt.frame(FRAME);
    let costs = "Item,Cost,When\n\"Tea, green\",$4.50,1/5/2026\nMugs,\"$1,200\",9:30 AM\n";
    let files = vec![
        folder.file("Costs.csv", costs),
        folder.file("Broken.csv", "a,\"b\nc"),
        folder.file("revenue.tsv", "Shop\tSales\nParis\t12%\n"),
    ];
    w.rt.resolve_file_dialog_files(Some(files)).unwrap();
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    let names: Vec<_> = p.tables.iter().map(|t| &*t.name).collect();
    // A name that is taken gets a number of its own.
    assert_eq!(names, ["Revenue", "Summary", "Costs", "revenue copy"]);
    assert_eq!(
        (p.selected.clone(), p.tables[2].sheet.header),
        (vec![2, 3], true)
    );
    assert_eq!((p.tables[2].cols, p.tables[2].rows), (3, 3));
    let shown = |i, at| w.rt.state.project().results.display(i, at);
    assert_eq!(shown(2, Pos::new(0, 1)), "Tea, green");
    assert_eq!([shown(2, B2), shown(2, B3)], ["$4.50", "$1,200.00"]);
    assert_eq!(
        [shown(2, Pos::new(2, 1)), shown(2, Pos::new(2, 2))],
        ["Jan 5, 2026", "9:30 AM"]
    );
    assert_eq!(shown(3, B2), "12%");
    let message = "Couldn’t import Broken.csv. A quoted field is missing its closing quote.";
    assert_eq!(said(&w), message);
    // They don't cover anything.
    let area = |i: usize| (p.tables[i].position.get(), p.tables[i].size());
    let apart = |([ax, ay], [aw, ah]): ([f32; 2], [f32; 2]),
                 ([bx, by], [bw, bh]): ([f32; 2], [f32; 2])| {
        ax + aw <= bx || bx + bw <= ax || ay + ah <= by || by + bh <= ay
    };
    for (a, b) in [(0, 2), (1, 2), (0, 3), (1, 3), (2, 3)] {
        assert!(apart(area(a), area(b)), "{a} and {b}");
    }
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables.len(), 2);
}

#[test]
fn a_high_table_gets_room_for_all_of_its_lines() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-A1");
    // The lines are there only once the formula is calculated.
    let tall = folder.file("tall.csv", "Notes\n\"=REPT(\"\"line\n\"\",20)\"\n");
    // There is room for two ordinary rows between the tables, and not for twenty lines.
    w.rt.update(|s, tx| {
        let p = s.project();
        let [x, y] = p.tables[0].position.get();
        let below = y + p.tables[0].size()[1] + 200.0;
        p.tables[1].position.set([x, below]);
        s.import_files(&[tall], None, tx);
    });
    let p = w.rt.state.project();
    let [x, y] = p.tables[2].position.get();
    let [width, height] = p.tables[2].size();
    assert!(height > 400.0);
    for t in &p.tables[..2] {
        let ([tx, ty], [tw, th]) = (t.position.get(), t.size());
        assert!(x + width <= tx || tx + tw <= x || y + height <= ty || ty + th <= y);
    }
}

#[test]
fn dropped_files_land_where_they_are_dropped_and_others_are_refused() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-A1");
    let (x, y) = w.at("canvas");
    let sales = folder.file("Sales.CSV", "Shop;Sales\nParis;5\n");
    w.rt.drop_files(vec![sales.clone(), sales], Some((x, y)));
    w.rt.frame(FRAME);
    let s = &w.rt.state;
    let p = s.project();
    let at = |i: usize| p.tables[i].position.get();
    let ([px, py], [width, height]) = (p.pan.get(), s.viewport);
    assert!(
        (at(2)[0] + px - width / 2.0).abs() < 1.0 && (at(2)[1] + py - height / 2.0).abs() < 1.0
    );
    assert_eq!(
        at(3),
        [at(2)[0] + p.tables[2].size()[0] + layout::GAP, at(2)[1]]
    );
    assert_eq!((p.results.display(2, B2), s.dropping), ("5".into(), false));

    w.rt.drop_files(vec![folder.file("photo.png", "")], Some((x, y)));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables.len(), 4);
    assert!(said(&w).starts_with("Drop CSV"));
    let wide = (0..101)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let gone = folder.0.join("gone.csv");
    for (file, why) in [
        (
            folder.file("wide.csv", &wide),
            "A table holds up to 100 columns and 2,000 rows.",
        ),
        (folder.file("empty.csv", " \n"), "There is nothing in it."),
        (
            folder.file("commas.csv", &"1,".repeat(1 << 20)),
            "A table holds up to 100 columns and 2,000 rows.",
        ),
        (
            gone,
            "Check that it is still there and that you may open it.",
        ),
    ] {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        w.rt.update(|s, tx| s.import_files(&[file], None, tx));
        assert_eq!(said(&w), format!("Couldn’t import {name}. {why}"));
    }
    assert_eq!(w.rt.state.project().tables.len(), 4);
}

#[test]
fn a_table_is_exported_as_it_is_shown() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-A1");
    w.menu("table-0-col-0", "filter:0:2");
    w.rt.update(|s, tx| s.act("export", tx));
    w.rt.frame(FRAME);
    let path = folder.file("Revenue.csv", "What was there before");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    assert_eq!(said(&w), "Exported Revenue.csv.");
    let text = std::fs::read_to_string(&path).unwrap();
    let rows = "Channel,Sales,Costs,Profit\nRetail,\"$3,200.00\",\"$1,650.00\",\"$1,550.00\"";
    assert_eq!(text.replace("\r\n", "\n").trim_end(), rows);
    // Nothing else is left in the folder. If it can't be written, the old file stays as it was.
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 1);
    let locked = folder.0.join("missing/Revenue.csv");
    w.rt.update(|s, tx| s.act("export", tx));
    w.rt.frame(FRAME);
    w.rt.resolve_file_dialog(Some(locked)).unwrap();
    w.rt.frame(FRAME);
    let notice = "Couldn’t save the file. Check the destination.";
    assert_eq!(w.rt.state.notice, Some(notice));
    // It comes back as the same values.
    w.rt.update(|s, tx| s.import_files(&[path], None, tx));
    assert_eq!(
        w.rt.state.project().results.value(2, B2),
        Value::num(3200.0)
    );
}
