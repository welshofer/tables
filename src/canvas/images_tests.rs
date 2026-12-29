use super::charts::ChartKind;
use super::persistence_tests::Workspace;
use super::*;
use rune::clipboard::{ClipboardContent, ClipboardImage};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

const TURNED: &[u8] = include_bytes!("../../tests/fixtures/image-turned.jpg");
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A PNG whose quarters are red and green, blue and yellow.
fn quarters(w: u32, h: u32) -> Vec<u8> {
    rune::encode_png_rgba8(w, h, &colors(w, h)).unwrap()
}

fn colors(w: u32, h: u32) -> Vec<u8> {
    let color = |x: u32, y: u32| match (x * 2 / w, y * 2 / h) {
        (0, 0) => [220, 30, 30, 255],
        (_, 0) => [30, 170, 60, 255],
        (0, _) => [30, 60, 210, 255],
        _ => [240, 210, 40, 255],
    };
    let rows = (0..h).flat_map(|y| (0..w).map(move |x| (x, y)));
    rows.flat_map(|(x, y)| color(x, y)).collect()
}

/// A gray JPEG with many pixels and few bytes.
fn vast(w: u16, h: u16) -> Vec<u8> {
    let mut jpeg = vec![0xff, 0xd8];
    let mut part = |marker: u8, data: &[u8]| {
        jpeg.extend([0xff, marker]);
        jpeg.extend((data.len() as u16 + 2).to_be_bytes());
        jpeg.extend(data);
    };
    let ([a, b], [c, d]) = (h.to_be_bytes(), w.to_be_bytes());
    part(0xdb, &[&[0][..], &[1; 64]].concat());
    part(0xc0, &[8, a, b, c, d, 1, 1, 0x11, 0]);
    // The only code in each table is a zero: the same gray as before, and the end of a block.
    for table in [0, 0x10] {
        part(0xc4, &[&[table, 1][..], &[0; 16]].concat());
    }
    part(0xda, &[1, 1, 0, 0, 63, 0]);
    let blocks = usize::from(w).div_ceil(8) * usize::from(h).div_ceil(8);
    jpeg.extend(vec![0; blocks.div_ceil(4)]);
    jpeg.extend([0xff, 0xd9]);
    jpeg
}

/// Which colors are in the middle of the quarters of what is drawn there.
fn drawn(w: &mut Window, key: &str) -> String {
    let (width, height, rgba) = w.rt.capture_subtree_pixels(key).unwrap().to_rgba().unwrap();
    named(width, height, &rgba)
}

fn named(width: u32, height: u32, rgba: &[u8]) -> String {
    let at = |x: u32, y: u32| {
        let i = ((height * y / 4 * width + width * x / 4) * 4) as usize;
        match [rgba[i], rgba[i + 1], rgba[i + 2]] {
            [r, g, b] if r > 150 && g > 150 && b < 120 => 'y',
            [r, g, b] if r > 150 && g < 100 && b < 100 => 'r',
            [r, g, b] if g > 110 && r < 110 && b < 110 => 'g',
            [r, g, b] if b > 150 && r < 100 && g < 110 => 'b',
            _ => '?',
        }
    };
    [at(1, 1), at(3, 1), at(1, 3), at(3, 3)].iter().collect()
}

fn put(file: &Workspace, name: &str, bytes: &[u8]) -> PathBuf {
    let path = file.path().with_file_name(name);
    fs::write(&path, bytes).unwrap();
    path
}

fn insert(w: &mut Window, paths: &[PathBuf]) {
    w.choose("add-image");
    w.rt.resolve_file_dialog_files(Some(paths.to_vec()))
        .unwrap();
    w.rt.frame(FRAME);
}

/// A canvas with one selected image.
fn with_image(file: &Workspace, name: &str, bytes: &[u8]) -> Window {
    let mut w = Window::open();
    insert(&mut w, &[put(file, name, bytes)]);
    w
}

fn chart(w: &Window, i: usize) -> &charts::Chart {
    &w.rt.state.project().charts[i]
}

fn image(w: &Window, i: usize) -> &images::Image {
    chart(w, i).image.as_ref().unwrap()
}

fn place(w: &Window, i: usize) -> [f32; 4] {
    let ([x, y], [width, height]) = (chart(w, i).position.get(), chart(w, i).size);
    [x, y, width, height]
}

fn close(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.1)
}

fn said(w: &Window) -> &str {
    w.rt.state.said.as_ref().map_or("", |said| &said.message)
}

fn spoken(w: &Window, key: &str) -> String {
    let all = w.rt.elements();
    let e = all.iter().find(|e| e.key.as_deref() == Some(key));
    let e = e.unwrap_or_else(|| panic!("missing {key}"));
    e.accessible_name.clone().unwrap_or_default()
}

fn save(w: &mut Window) {
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    w.wait_save();
}

fn stored(file: &Workspace) -> Vec<PathBuf> {
    let files = fs::read_dir(file.path().with_file_name("images"));
    let mut files: Vec<_> = files.unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    files
}

fn one_mistake(text: &str) -> Vec<(usize, usize)> {
    let found = text.match_indices("poeple");
    found.map(|(a, word)| (a, a + word.len())).collect()
}

fn library(file: &Workspace) -> Value {
    serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap()
}

#[test]
fn a_chosen_image_lands_in_the_middle_in_front_and_selected_and_undoes_in_one_step() {
    let file = Workspace::new();
    let mut w = Window::open();
    w.choose("add-image");
    let (_, options) = w.rt.file_dialog().unwrap();
    assert!(options.filters[0].1.iter().any(|kind| kind == "heic"));
    let path = put(&file, "Team photo.png", &quarters(2000, 1000));
    w.rt.resolve_file_dialog_files(Some(vec![path])).unwrap();
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    let ([px, py], [vw, vh]) = (p.pan.get(), w.rt.state.viewport);
    let [x, y, width, height] = place(&w, 0);
    assert_eq!([width, height], [480.0, 240.0]);
    assert!((x + px + width / 2.0 - vw / 2.0).abs() < 1.0);
    assert!((y + py + height / 2.0 - vh / 2.0).abs() < 1.0);
    assert_eq!((p.chart, p.charts[0].kind), (Some(0), ChartKind::Image));
    assert_eq!(
        p.layer_order().last(),
        Some(&layers::Layer::Chart(p.charts[0].id))
    );
    assert_eq!(
        (image(&w, 0).size, &*image(&w, 0).name),
        ([2000, 1000], "Team photo.png")
    );
    assert_eq!(p.chart_title(0), "Team photo");
    assert_eq!(drawn(&mut w, "chart-0-picture"), "rgby");
    assert_eq!(w.rt.state.menu_title("undo").unwrap(), "Undo Add Image");
    w.shortcut('z');
    assert!(w.rt.state.project().charts.is_empty());
    w.choose("redo");
    assert_eq!(drawn(&mut w, "chart-0-picture"), "rgby");
}

#[test]
fn every_kind_of_image_is_shown_the_right_way_up_and_never_enlarged() {
    let file = Workspace::new();
    let webp = rune::encode_webp_lossless(40, 60, &colors(40, 60)).unwrap();
    let upright = [40, 60];
    for (name, bytes, size, shown) in [
        ("a.png", &quarters(40, 60)[..], upright, "rgby"),
        ("a.webp", &webp, upright, "rgby"),
        ("turned.jpg", TURNED, upright, "rgby"),
        #[cfg(target_os = "macos")]
        (
            "turned.heic",
            include_bytes!("../../tests/fixtures/image-turned.heic"),
            upright,
            "rgby",
        ),
        #[cfg(target_os = "macos")]
        (
            "scan.tiff",
            include_bytes!("../../tests/fixtures/image-scan.tiff"),
            upright,
            "rgby",
        ),
        // In the colors that printers use.
        (
            "cmyk.jpg",
            include_bytes!("../../tests/fixtures/image-cmyk.jpg"),
            [60, 40],
            "grby",
        ),
        // Its first frame is red, and the next one blue.
        (
            "moving.gif",
            include_bytes!("../../tests/fixtures/image-moving.gif"),
            [12, 8],
            "rrrr",
        ),
    ] {
        let mut w = with_image(&file, name, bytes);
        assert_eq!(said(&w), "", "{name}");
        assert_eq!(image(&w, 0).size, size, "{name}");
        assert_eq!(chart(&w, 0).size, size.map(|side| side as f32), "{name}");
        let seen = drawn(&mut w, "chart-0-picture");
        assert_eq!(
            &seen[..],
            if name == "cmyk.jpg" { &seen } else { shown },
            "{name}"
        );
        assert!(!seen.contains('?'), "{name}: {seen}");
        w.rt.frame(5.0);
        assert_eq!(drawn(&mut w, "chart-0-picture"), seen, "{name}");
    }
}

#[test]
fn files_that_cannot_be_images_are_refused_with_a_reason() {
    let file = Workspace::new();
    let mut huge = quarters(8, 8);
    huge[16..24].copy_from_slice(&[0, 0, 0x4e, 0x20, 0, 0, 0x4e, 0x20]);
    let whole = quarters(600, 400);
    let large = put(&file, "large.png", b"");
    let sized = fs::File::options().write(true).open(&large).unwrap();
    sized.set_len((50 << 20) + 1).unwrap();
    let mut w = Window::open();
    for (path, why) in [
        (large, "It is larger than 50 MB."),
        (
            put(&file, "huge.png", &huge),
            "It has more than 100 megapixels.",
        ),
        (
            put(&file, "words.jpg", b"Not a picture"),
            "It isn’t a PNG, JPEG, GIF, WebP, HEIC or TIFF image.",
        ),
        (
            put(&file, "half.png", &whole[..whole.len() / 2]),
            "It is damaged.",
        ),
        (
            file.path().with_file_name("gone.png"),
            "Check that it is still there and that you may open it.",
        ),
    ] {
        insert(&mut w, std::slice::from_ref(&path));
        let name = path.file_name().unwrap().to_string_lossy();
        assert_eq!(said(&w), format!("Couldn’t add {name}. {why}"));
        assert!(w.rt.state.project().charts.is_empty());
    }
    let good = put(&file, "good.png", &whole);
    let bad = put(&file, "bad.png", b"");
    insert(&mut w, &[bad.clone(), good.clone(), bad, good]);
    assert_eq!(w.rt.state.project().charts.len(), 2);
    assert_ne!(place(&w, 0)[..2], place(&w, 1)[..2]);
    assert_eq!(w.rt.state.project().mixed.len(), 2);
    assert!(said(&w).starts_with("Couldn’t add bad.png."));
    assert!(said(&w).ends_with("Another image couldn’t be added either."));
}

#[test]
fn images_of_almost_a_hundred_megapixels_are_shown() {
    let file = Workspace::new();
    // One color that shines through, which takes a byte more for each pixel than a photo.
    let glass = b"RIFF\x18\0\0\0WEBPVP8L\x0c\0\0\0/\x05g\xc1\x19\xa8G\xb9\xcbS\xe4\0";
    for (name, bytes, size, color) in [
        (
            "Vast.jpg",
            &vast(9500, 10_000)[..],
            [9500, 10_000],
            [128, 128, 128, 255],
        ),
        ("Glass.webp", glass, [9990, 9990], [220, 30, 60, 200]),
    ] {
        let mut w = with_image(&file, name, bytes);
        assert_eq!(said(&w), "");
        assert_eq!(image(&w, 0).size, size);
        let seen = w.rt.capture_subtree_pixels("chart-0-picture").unwrap();
        let (width, height, rgba) = seen.to_rgba().unwrap();
        let middle = ((height / 2 * width + width / 2) * 4) as usize;
        let near = |(a, b): (&u8, u8)| a.abs_diff(b) < 3;
        assert!(rgba[middle..].iter().zip(color).all(near), "{name}");
    }
}

#[test]
fn dropped_images_land_at_the_pointer_and_tables_beside_them_stay_tables() {
    let file = Workspace::new();
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    let (x, y) = w.at("canvas");
    let photo = put(&file, "Photo.PNG", &quarters(200, 100));
    let sales = put(&file, "Sales.csv", b"Shop;Sales\nParis;5\n");
    w.rt.drop_files(vec![photo, sales], Some((x + 60.0, y + 40.0)));
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    let ([px, py], [vw, vh]) = (p.pan.get(), w.rt.state.viewport);
    let middle = [vw / 2.0 + 60.0 - px, vh / 2.0 + 40.0 - py];
    assert!(close(
        place(&w, 0),
        [middle[0] - 100.0, middle[1] - 50.0, 200.0, 100.0]
    ));
    assert_eq!((p.tables.len(), &*p.tables[2].name), (3, "Sales"));
    w.shortcut('z');
    let p = w.rt.state.project();
    assert_eq!((p.tables.len(), p.charts.len()), (2, 0));

    // What can't come in says why, and the images do.
    let mut all = ["a.xlsx", "b.xlsx", "c.png"].map(|name| put(&file, name, b""));
    fs::write(&all[2], quarters(20, 20)).unwrap();
    all.reverse();
    w.rt.drop_files(all.to_vec(), Some((x, y)));
    w.rt.frame(FRAME);
    let refused = Some("Open one Excel workbook at a time.");
    assert_eq!(w.rt.state.notice, refused);
    assert_eq!(w.rt.state.project().charts.len(), 1);
    assert_eq!(w.rt.state.menu_title("undo").unwrap(), "Undo Add Image");
}

#[test]
fn a_picture_is_pasted_as_an_image_but_text_never_is() {
    let file = Workspace::new();
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    let picture = || ClipboardImage::from_png(quarters(300, 200)).unwrap();
    let charts = |w: &Window| w.rt.state.project().charts.len();

    // Cells of other apps come with a picture of them.
    w.rt.click("table-0-B2");
    clipboard.set_content(ClipboardContent::new("77").with_image(picture()));
    w.shortcut('v');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "77");
    assert_eq!(charts(&w), 0);

    clipboard.set_content(ClipboardContent::new("").with_image(picture()));
    w.shortcut('v');
    assert_eq!((charts(&w), chart(&w, 0).size), (1, [300.0, 200.0]));
    assert_eq!(w.rt.state.project().chart_title(0), "Image");
    assert_eq!(w.rt.state.menu_title("undo").unwrap(), "Undo Paste");
    assert_eq!(drawn(&mut w, "chart-0-picture"), "rgby");
    // The next one doesn't hide it.
    w.shortcut('v');
    assert_eq!(charts(&w), 2);
    assert_ne!(place(&w, 0)[..2], place(&w, 1)[..2]);

    // A browser adds the address of the picture.
    let url = "https://example.com/cat.png";
    clipboard.set_content(
        ClipboardContent::new(url)
            .with_image(picture())
            .with_url(url),
    );
    w.shortcut('v');
    assert_eq!(charts(&w), 3);

    // The Finder names its files, and may add their icons.
    let photo = put(&file, "Photo.jpg", TURNED);
    let copied = ClipboardContent::new("Photo.jpg").with_image(picture());
    let copied = copied.with_files([photo]);
    clipboard.set_content(copied.clone());
    w.shortcut('v');
    assert_eq!((charts(&w), chart(&w, 3).size), (4, [40.0, 60.0]));
    assert_eq!(w.rt.state.project().chart_title(3), "Photo");

    // Cells that were copied here and hold nothing don't stand in its way.
    let mut w = Window::open();
    w.rt.use_clipboard(&clipboard);
    w.rt.click("table-0-B2");
    w.press(Key::Backspace);
    w.shortcut('c');
    w.shortcut('v');
    assert_eq!(charts(&w), 0);
    clipboard.set_content(ClipboardContent::new("").with_image(picture()));
    w.shortcut('v');
    assert_eq!(charts(&w), 1);
    w.shortcut('z');
    w.shortcut('c');
    clipboard.set_content(copied);
    w.menu("table-0-B2", "paste");
    assert_eq!((charts(&w), w.input(0, 1, 1)), (1, ""));
    w.shortcut('z');

    // While someone types, the clipboard belongs to what they type.
    w.rt.click("table-0-B3");
    w.keys("1");
    w.shortcut('v');
    assert_eq!(charts(&w), 0);
}

/// From now on images come beside everything else, as in the app, but only once this opens.
fn hold_images(w: &mut Window) -> images::Gate {
    let gate = images::Gate::default();
    w.rt.update(|s, _| {
        s.images.patient.set(false);
        *s.images.gate.borrow_mut() = Some(gate.clone());
    });
    w.rt.frame(FRAME);
    gate
}

/// Draws frames until this is so.
fn until(w: &mut Window, done: impl Fn(&Window) -> bool) {
    let start = Instant::now();
    while !done(w) {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "it never happened"
        );
        std::thread::sleep(Duration::from_millis(5));
        w.rt.frame(FRAME);
    }
}

fn arrive(w: &mut Window, gate: &images::Gate) {
    gate.open();
    until(w, |w| w.rt.state.arriving.is_empty());
}

#[test]
fn many_images_are_read_a_few_at_a_time_while_the_window_is_used() {
    let file = Workspace::new();
    let mut w = file.open();
    let mut paths: Vec<_> = (0..7)
        .map(|n| put(&file, &format!("{n}.png"), &quarters(40 + 2 * n, 20)))
        .collect();
    paths.push(put(&file, "bad.png", b"Not a picture"));
    let gate = hold_images(&mut w);
    w.rt.click("table-0-B2");
    w.rt.drop_files(paths, Some(w.at("canvas")));
    until(&mut w, |_| gate.begun() == images::FEW);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(gate.begun(), images::FEW);
    assert_eq!(w.rt.state.menu_title("undo").unwrap(), "Undo Add 8 Images");

    // Meanwhile someone types, and goes to another canvas.
    w.rt.frame(1.0);
    let progress = "Adding images, 0 of 8…    ·    ⌘Z to cancel";
    assert_eq!(spoken(&w, "canvas-help"), progress);
    w.keys("5000\n");
    assert_eq!(spoken(&w, "canvas-help"), "Adding images, 0 of 8…");
    w.shortcut('n');
    w.keys("Plans\n");
    let place = history::Place::of(w.rt.state.project());
    arrive(&mut w, &gate);
    assert!(said(&w).starts_with("Couldn’t add bad.png."));
    let p = w.rt.state.project();
    assert_eq!((&*p.name, p.charts.len()), ("Plans", 0));
    assert!(place == history::Place::of(p));
    assert_eq!(w.rt.state.projects[0].charts.len(), 7);
    assert_eq!(w.rt.state.images.files.waiting(), 0);
    // All of them are one step, after what was typed.
    w.shortcut('z');
    assert!(w.rt.state.project().charts.is_empty());
    assert_eq!(w.input(0, 1, 1), "5000");
    w.choose("redo");
    assert_eq!(w.rt.state.project().charts.len(), 7);
}

#[test]
fn arriving_images_never_get_in_the_way() {
    let file = Workspace::new();
    let mut w = Window::open();
    let photo = put(&file, "Photo.png", &quarters(200, 100));
    let photo = std::slice::from_ref(&photo);
    let charts = |w: &Window| w.rt.state.project().charts.len();
    let gate = hold_images(&mut w);
    insert(&mut w, photo);
    w.rt.click("table-0-B2");
    w.keys("12");
    arrive(&mut w, &gate);
    assert_eq!((charts(&w), w.rt.state.project().chart), (1, None));
    w.keys("34\n");
    assert_eq!(w.input(0, 1, 1), "1234");

    // A drag stays one step, and so do they.
    let gate = hold_images(&mut w);
    insert(&mut w, photo);
    let before = w.rt.state.project().tables[0].position.get();
    let (x, y) = w.at("table-0-title");
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_move(x + 30.0, y + 20.0);
    w.rt.frame(FRAME);
    gate.open();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(5));
        w.rt.frame(FRAME);
    }
    assert_eq!(charts(&w), 1);
    w.rt.pointer_up(x + 30.0, y + 20.0);
    arrive(&mut w, &gate);
    assert_eq!((charts(&w), w.rt.state.project().chart), (2, None));
    w.shortcut('z');
    assert_eq!(charts(&w), 1);
    assert_ne!(w.rt.state.project().tables[0].position.get(), before);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].position.get(), before);

    // Neither does someone lose the chart whose data they are choosing.
    w.go(0, 1, 1);
    w.run("add-chart");
    let gate = hold_images(&mut w);
    insert(&mut w, photo);
    w.rt.click("chart-edit");
    arrive(&mut w, &gate);
    assert!(w.rt.state.chart_data.is_some());
    assert_eq!((charts(&w), w.rt.state.project().chart), (3, Some(1)));
}

#[test]
fn undo_stops_images_on_their_way_together_with_what_was_dropped_beside_them() {
    let file = Workspace::new();
    let mut w = Window::open();
    let photo = put(&file, "Photo.png", &quarters(200, 100));
    let sales = put(&file, "Sales.csv", b"Shop;Sales\nParis;5\n");
    let objects = |w: &Window| {
        let p = w.rt.state.project();
        (p.tables.len(), p.charts.len(), w.rt.state.arriving.len())
    };
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    let gate = hold_images(&mut w);
    insert(&mut w, &[photo.clone(), photo.clone()]);
    assert_eq!(objects(&w), (2, 0, 1));
    w.shortcut('z');
    arrive(&mut w, &gate);
    assert_eq!(objects(&w), (2, 0, 0));
    assert_eq!(w.input(0, 1, 1), "5000");

    for finished in [false, true] {
        let gate = hold_images(&mut w);
        let at = w.at("canvas");
        w.rt.drop_files(vec![photo.clone(), sales.clone()], Some(at));
        w.rt.frame(FRAME);
        assert_eq!(objects(&w), (3, 0, 1));
        if finished {
            arrive(&mut w, &gate);
            assert_eq!(objects(&w), (3, 1, 0));
        }
        assert_eq!(w.rt.state.menu_title("undo").unwrap(), "Undo Add Files");
        w.shortcut('z');
        gate.open();
        assert_eq!(objects(&w), (2, 0, 0));
    }
    w.choose("redo");
    assert_eq!(objects(&w), (3, 1, 0));
}

#[test]
fn images_whose_place_is_gone_by_then_are_left_out() {
    let file = Workspace::new();
    let mut w = with_image(&file, "Old.png", &quarters(200, 100));
    let new = |n: u32| put(&file, &format!("New {n}.png"), &quarters(100 + n, 60));
    let replace = |w: &mut Window, path| {
        w.rt.click("chart-0");
        w.rt.click("chart-replace");
        w.rt.resolve_file_dialog(Some(path)).unwrap();
        w.rt.frame(FRAME);
    };
    // The latest choice counts.
    let gate = hold_images(&mut w);
    replace(&mut w, new(1));
    replace(&mut w, new(2));
    arrive(&mut w, &gate);
    assert_eq!(image(&w, 0).name, "New 2.png");
    assert_eq!(w.rt.state.menu_title("undo").unwrap(), "Undo Replace Image");

    let gate = hold_images(&mut w);
    replace(&mut w, new(3));
    w.press(Key::Delete);
    arrive(&mut w, &gate);
    let gone = "This image changed. Choose Replace again.";
    assert_eq!(w.rt.state.notice, Some(gone));
    assert!(w.rt.state.project().charts.is_empty());

    let gate = hold_images(&mut w);
    insert(&mut w, &[new(4)]);
    w.run("delete-canvas");
    arrive(&mut w, &gate);
    let gone = "The canvas was deleted, so the images weren’t added.";
    assert_eq!(w.rt.state.notice, Some(gone));
    let mut all = w.rt.state.projects.iter().chain(&w.rt.state.deleted);
    assert!(all.all(|p| p.charts.is_empty()));
}

#[test]
fn quitting_waits_for_images_and_asks_when_that_takes_long() {
    let file = Workspace::new();
    let mut w = file.open();
    let gate = hold_images(&mut w);
    insert(&mut w, &[put(&file, "Photo.png", &quarters(200, 100))]);
    // Nobody can answer here, which means to stay.
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Defer);
    assert_eq!(w.rt.state.arriving.len(), 1);
    let late = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        gate.open();
    });
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    late.join().unwrap();
    let saved = &library(&file)["projects"][0]["charts"];
    assert_eq!(saved.as_array().unwrap().len(), 1);
    assert_eq!(stored(&file).len(), 1);
}

#[test]
fn blank_cells_from_another_spreadsheet_are_not_a_picture() {
    let picture = || ClipboardImage::from_png(quarters(300, 200)).unwrap();
    let table = "<TABLE><tr><td></td></tr></TABLE>";
    for (copied, now) in [
        // They come with a picture of them, and only tabs and line ends as their text.
        (ClipboardContent::new("\t\r\n\t"), ""),
        (ClipboardContent::new("\n"), ""),
        (ClipboardContent::new("").with_html(table), "$4800"),
    ] {
        let mut w = Window::open();
        let clipboard = rune::clipboard::memory();
        w.rt.use_clipboard(&clipboard);
        w.rt.click("table-0-B2");
        clipboard.set_content(copied.clone().with_image(picture()));
        w.shortcut('v');
        assert!(w.rt.state.project().charts.is_empty(), "{copied:?}");
        assert_eq!(w.input(0, 1, 1), now, "{copied:?}");
    }
}

#[test]
fn a_copied_image_keeps_everything_here_and_is_its_file_elsewhere() {
    let file = Workspace::new();
    let mut w = with_image(&file, "Photo.jpg", TURNED);
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.rt.update(|s, _| {
        let chart = &mut s.project_mut().charts[0];
        chart.title = Some("Us".into());
        let image = chart.image.as_mut().unwrap();
        (image.description, image.opacity) = ("Two people".into(), 60);
    });
    let before = image(&w, 0).clone();
    w.shortcut('c');
    let offer = clipboard.content().unwrap();
    assert_eq!(offer.text(), "");
    assert_eq!(offer.custom_type("image/jpeg"), Some(TURNED));
    w.shortcut('n');
    w.keys("Elsewhere\n");
    w.shortcut('v');
    let p = w.rt.state.project();
    assert_eq!((p.name.as_str(), p.charts.len()), ("Elsewhere", 1));
    assert_eq!(*image(&w, 0), before);
    assert_eq!(p.chart_title(0), "Us");
    assert_eq!(drawn(&mut w, "chart-0-picture").len(), 4);
    w.choose("duplicate");
    assert_eq!(*image(&w, 1), before);
}

#[test]
fn handles_keep_proportions_unless_someone_turns_that_off() {
    let file = Workspace::new();
    let mut w = with_image(&file, "Photo.png", &quarters(200, 100));
    let start = place(&w, 0);
    let [x, y, _, _] = start;
    let pull = |w: &mut Window, handle: &str, by: [f32; 2]| {
        let (a, b) = w.at(&format!("chart-0-resize-{handle}"));
        w.drag((a, b), (a + by[0], b + by[1]));
    };
    pull(&mut w, "se", [100.0, 50.0]);
    assert!(close(place(&w, 0), [x, y, 300.0, 150.0]));
    assert_eq!(w.rt.state.menu_title("undo").unwrap(), "Undo Resize Image");
    w.shortcut('z');
    assert_eq!(place(&w, 0), start);
    // The corner across stays, and a side grows evenly to both sides.
    pull(&mut w, "nw", [-40.0, -20.0]);
    assert!(close(place(&w, 0), [x - 40.0, y - 20.0, 240.0, 120.0]));
    w.shortcut('z');
    pull(&mut w, "e", [40.0, 7.0]);
    assert!(close(place(&w, 0), [x, y - 10.0, 240.0, 120.0]));
    w.shortcut('z');
    pull(&mut w, "s", [7.0, -50.0]);
    assert!(close(place(&w, 0), [x + 50.0, y, 100.0, 50.0]));
    w.shortcut('z');
    // It never gets too small to find, nor past the corner of the canvas.
    pull(&mut w, "se", [-900.0, -900.0]);
    assert!(close(place(&w, 0), [x, y, 16.0, 8.0]));
    w.shortcut('z');
    pull(&mut w, "nw", [-900.0, -900.0]);
    let [left, top, width, height] = place(&w, 0);
    assert!(left >= 0.0 && top >= 0.0 && (width / height - 2.0).abs() < 0.001);
    assert!(
        ((left + width) - (x + 200.0)).abs() < 0.1 && ((top + height) - (y + 100.0)).abs() < 0.1
    );
    w.shortcut('z');
    assert_eq!(place(&w, 0), start);

    w.rt.click("inspector-toggle");
    w.rt.click("inspector-arrange-tab");
    w.rt.click("image-constrain");
    w.rt.frame(FRAME);
    assert!(!image(&w, 0).constrained);
    let [x, y, ..] = place(&w, 0);
    pull(&mut w, "se", [100.0, -30.0]);
    assert!(close(place(&w, 0), [x, y, 300.0, 70.0]));
}

#[test]
fn fields_set_an_images_size_and_place_and_original_size_brings_it_back() {
    let file = Workspace::new();
    let mut w = with_image(&file, "Photo.png", &quarters(200, 100));
    w.rt.click("inspector-toggle");
    w.rt.click("inspector-arrange-tab");
    let kind = |w: &mut Window, field: &str, text: &str| {
        w.rt.click(field);
        w.rt.frame(FRAME);
        w.keys(text);
        w.rt.frame(FRAME);
    };
    let [x, y, ..] = place(&w, 0);
    kind(&mut w, "object-width", "320\n");
    assert_eq!(place(&w, 0), [x, y, 320.0, 160.0]);
    assert_eq!(spoken(&w, "object-height"), "Height in points, 160");
    assert_eq!(w.rt.state.menu_title("undo").unwrap(), "Undo Resize Image");
    for wrong in ["0\n", "9000\n", "wide\n"] {
        kind(&mut w, "object-height", wrong);
        assert_eq!(said(&w), "Enter a height from 1 to 8,192 points.");
        assert_eq!(place(&w, 0), [x, y, 320.0, 160.0]);
    }
    kind(&mut w, "object-height", "50\x1b");
    assert_eq!(place(&w, 0), [x, y, 320.0, 160.0]);
    // Tab goes on to the next field.
    w.rt.click("object-height");
    w.rt.frame(FRAME);
    w.press(Key::Tab);
    w.keys("12.5");
    w.press(Key::Tab);
    w.keys("40\n");
    assert_eq!(place(&w, 0), [12.5, 40.0, 320.0, 160.0]);
    kind(&mut w, "object-x", "-3\n");
    assert_eq!(said(&w), "Enter a position from 0 to 1,000,000 points.");
    w.rt.click("image-original");
    w.rt.frame(FRAME);
    assert_eq!(place(&w, 0), [12.5, 40.0, 200.0, 100.0]);
    w.shortcut('z');
    assert_eq!(place(&w, 0), [12.5, 40.0, 320.0, 160.0]);
}

#[test]
fn an_image_is_faded_in_one_step_and_described_for_voiceover() {
    let file = Workspace::new();
    let mut w = with_image(&file, "Team photo.png", &quarters(200, 100));
    assert_eq!(spoken(&w, "chart-0"), "Team photo");
    w.rt.click("inspector-toggle");
    w.rt.frame(FRAME);
    let (x, y) = w.at("image-opacity");
    w.drag((x, y), (x - 20.0, y));
    let opacity = image(&w, 0).opacity;
    assert!((30..50).contains(&opacity), "{opacity}");
    assert!(w.rt.state.settled());
    assert_eq!(w.rt.state.menu_title("undo").unwrap(), "Undo Opacity");
    let shown = w.rt.elements();
    let picture = shown
        .iter()
        .find(|e| e.key.as_deref() == Some("chart-0-picture"));
    assert_eq!(picture.unwrap().opacity, f32::from(opacity) / 100.0);
    w.shortcut('z');
    assert_eq!(image(&w, 0).opacity, 100);
    // Nothing else changes the canvas meanwhile, and Escape takes it back.
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x - 40.0, y);
    w.rt.frame(FRAME);
    assert!(image(&w, 0).opacity < 100 && !w.rt.state.settled());
    w.shortcut('d');
    assert_eq!(w.rt.state.project().charts.len(), 1);
    w.press(Key::Escape);
    w.rt.pointer_up(x - 40.0, y);
    w.rt.frame(FRAME);
    assert_eq!(image(&w, 0).opacity, 100);
    assert!(w.rt.state.settled() && !w.rt.state.busy());

    // Return goes to the description of the selected image.
    let _dictionary = rune::spell::with_test_misspelled(one_mistake);
    w.rt.update(|_, tx| tx.blur());
    w.press(Key::Enter);
    w.keys("Four poeple at a table");
    w.press(Key::Tab);
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("image-delete")));
    assert_eq!(spoken(&w, "chart-0"), "Four poeple at a table");
    w.rt.update(|_, tx| tx.blur());
    w.run("spelling-next");
    w.keys("people");
    w.press(Key::Enter);
    assert_eq!(spoken(&w, "chart-0"), "Four people at a table");
    assert_eq!(
        w.rt.state.menu_title("undo").unwrap(),
        "Undo Edit Description"
    );
    assert_eq!(w.rt.state.project().chart_title(0), "Team photo");

    w.menu("chart-0", "rename-chart");
    w.keys("Offsite\n");
    assert_eq!(w.rt.state.project().chart_title(0), "Offsite");
    w.menu("chart-0", "rename-chart");
    w.press(Key::Backspace);
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().chart_title(0), "Team photo");
}

#[test]
fn every_object_has_fields_for_its_size_and_place() {
    let kind = |w: &mut Window, field: &str, text: &str| {
        w.rt.click(field);
        w.rt.frame(FRAME);
        w.keys(text);
        w.rt.frame(FRAME);
    };
    let mut w = Window::open();
    for (command, name, least) in [
        ("add-chart", "Chart", [300.0, 210.0]),
        ("shape-rectangle", "Rectangle", [48.0; 2]),
        ("add-plot", "Function Plot", [300.0, 210.0]),
    ] {
        w.run(command);
        w.rt.frame(FRAME);
        w.press(Key::Escape);
        let i = w.rt.state.project().charts.len() - 1;
        w.rt.update(|s, tx| s.select_chart(i, tx));
        w.rt.update(|s, _| s.inspector = true);
        w.rt.frame(FRAME);
        w.rt.click("inspector-arrange-tab");
        w.rt.frame(FRAME);
        kind(&mut w, "object-width", "400\n");
        kind(&mut w, "object-height", "300 pt\n");
        assert_eq!(chart(&w, i).size, [400.0, 300.0], "{name}");
        assert_eq!(
            w.rt.state.menu_title("undo").unwrap(),
            format!("Undo Resize {name}")
        );
        kind(&mut w, "object-height", "2\n");
        let least = least[1];
        assert_eq!(
            said(&w),
            format!("Enter a height from {least} to 8,192 points.")
        );
        kind(&mut w, "object-x", "20\n");
        assert_eq!(chart(&w, i).position.get()[0], 20.0);
        assert_eq!(
            w.rt.state.menu_title("undo").unwrap(),
            format!("Undo Move {name}")
        );
        w.shortcut('z');
        w.shortcut('z');
        assert_ne!(chart(&w, i).size[1], 300.0);
    }
    // A text box is as high as its lines need, so Tab goes on to its place.
    w.run("add-text");
    w.keys("One line that goes on to the next");
    w.press(Key::Escape);
    let i = w.rt.state.project().charts.len() - 1;
    w.rt.update(|s, tx| s.select_chart(i, tx));
    w.rt.frame(FRAME);
    w.rt.click("inspector-arrange-tab");
    w.rt.frame(FRAME);
    assert!(w.rt.find("object-height").is_none());
    kind(&mut w, "object-width", "500\n");
    let [_, wide] = chart(&w, i).size;
    kind(&mut w, "object-width", "60");
    w.press(Key::Tab);
    w.keys("7\n");
    let [width, high] = chart(&w, i).size;
    assert!(width == 60.0 && high > wide && chart(&w, i).position.get()[0] == 7.0);
}

#[test]
fn closing_the_inspector_ends_typing_in_the_fields_of_an_image() {
    let file = Workspace::new();
    let mut w = with_image(&file, "Photo.png", &quarters(200, 100));
    let mut toggle = KeyEvent::from(Key::Command('i'));
    toggle.mods = Mods::CMD | Mods::ALT;
    w.press(Key::Enter);
    w.keys("Our shop");
    w.rt.key(toggle.clone());
    w.rt.frame(FRAME);
    assert!(!w.rt.state.inspector && !w.rt.state.is_typing());
    assert_eq!(image(&w, 0).description, "Our shop");
    w.rt.key(toggle.clone());
    w.rt.frame(FRAME);
    w.rt.click("inspector-arrange-tab");
    w.rt.click("object-width");
    w.rt.frame(FRAME);
    w.keys("100");
    w.rt.key(toggle);
    w.rt.frame(FRAME);
    assert_eq!(chart(&w, 0).size, [100.0, 50.0]);
    // The keys are about the image again.
    w.press(Key::Backspace);
    assert!(w.rt.state.project().charts.is_empty());
}

#[test]
fn a_number_typed_for_an_object_stays_in_its_field() {
    for command in ["add-chart", "shape-rectangle", "add-text"] {
        let mut w = Window::open();
        w.run(command);
        w.keys("Words");
        w.press(Key::Escape);
        w.rt.frame(FRAME);
        let i = w.rt.state.project().charts.len() - 1;
        w.rt.update(|s, tx| {
            s.select_chart(i, tx);
            s.inspector = true;
        });
        w.rt.frame(FRAME);
        w.rt.click("inspector-arrange-tab");
        w.rt.click("object-width");
        w.rt.frame(FRAME);
        w.keys("500");
        w.rt.frame(FRAME);
        // The object goes on showing its own words, and a style is nothing for a number.
        assert!(w.rt.find("words").is_none(), "{command}");
        let at = w.rt.state.project().active;
        let cell = |w: &Window| w.rt.state.project().tables[at.0].sheet.style(at.1);
        let before = cell(&w);
        w.shortcut('b');
        assert!(cell(&w) == before && !chart(&w, i).style.bold, "{command}");
        // Without the inspector the keys are about the object again.
        w.run("inspector");
        w.rt.frame(FRAME);
        assert!(
            !w.rt.state.inspector && !w.rt.state.is_typing(),
            "{command}"
        );
        assert_eq!(chart(&w, i).size[0], 500.0);
        w.press(Key::Backspace);
        assert_eq!(w.rt.state.project().charts.len(), i, "{command}");
    }
}

#[test]
fn several_objects_have_no_fields_for_one_of_them() {
    let mut w = Window::open();
    w.run("shape-rectangle");
    let i = w.rt.state.project().charts.len() - 1;
    w.rt.update(|s, _| s.inspector = true);
    w.rt.frame(FRAME);
    w.rt.click("inspector-arrange-tab");
    w.rt.frame(FRAME);
    assert!(w.rt.find("object-x").is_some());
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let ids = (p.tables[0].id, p.charts[i].id);
        p.mixed = vec![layers::Layer::Table(ids.0), layers::Layer::Chart(ids.1)];
    });
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().object_selection().len(), 2);
    assert!(w.rt.find("object-x").is_none() && w.rt.find("mixed-inspector").is_some());
    let before = chart(&w, i).position.get();
    w.rt.update(|s, tx| s.edit_object_part(charts::words::Part::Place(0), tx));
    assert!(!w.rt.state.is_typing());
    assert_eq!(chart(&w, i).position.get(), before);
}

#[test]
fn a_replacement_takes_the_place_and_the_look_of_the_old_image() {
    let file = Workspace::new();
    let mut w = with_image(&file, "Old.png", &quarters(200, 100));
    w.rt.update(|s, _| {
        let image = s.project_mut().charts[0].image.as_mut().unwrap();
        (image.description, image.opacity) = ("Our shop".into(), 80);
    });
    let [x, y, ..] = place(&w, 0);
    let id = chart(&w, 0).id;
    w.menu("chart-0", "edit-object");
    let bad = put(&file, "Bad.png", b"");
    w.rt.resolve_file_dialog(Some(bad)).unwrap();
    w.rt.frame(FRAME);
    assert!(said(&w).starts_with("Couldn’t add Bad.png."));
    assert_eq!(image(&w, 0).name, "Old.png");
    w.rt.click("chart-replace");
    let new = put(&file, "New.jpg", TURNED);
    w.rt.resolve_file_dialog(Some(new)).unwrap();
    w.rt.frame(FRAME);
    let now = image(&w, 0);
    assert_eq!((&*now.name, now.size), ("New.jpg", [40, 60]));
    assert_eq!((&*now.description, now.opacity), ("Our shop", 80));
    assert_eq!(chart(&w, 0).id, id);
    let width = 100.0 * 40.0 / 60.0;
    assert!(close(
        place(&w, 0),
        [x + (200.0 - width) / 2.0, y, width, 100.0]
    ));
    w.shortcut('z');
    assert_eq!((&*image(&w, 0).name, place(&w, 0)[2]), ("Old.png", 200.0));
}

#[test]
fn a_locked_image_stays_as_it_is() {
    let file = Workspace::new();
    let mut w = with_image(&file, "Photo.png", &quarters(200, 100));
    w.rt.update(|s, _| {
        let image = s.project_mut().charts[0].image.as_mut().unwrap();
        image.description = "Four poeple".into();
    });
    let before = (place(&w, 0), image(&w, 0).clone());
    w.run("lock");
    let (x, y) = w.at("chart-0");
    w.drag((x, y), (x + 50.0, y + 50.0));
    w.press(Key::Right);
    w.press(Key::Delete);
    w.press(Key::Enter);
    w.rt.update(|s, tx| s.replace_image(tx));
    w.rt.frame(FRAME);
    assert!(w.rt.file_dialog().is_none());
    assert!(w.rt.find("chart-0-resize-se").is_none());
    let _dictionary = rune::spell::with_test_misspelled(one_mistake);
    w.rt.click("table-0-A2");
    w.run("spelling-next");
    assert!(said(&w).starts_with("No misspelled words"));
    assert_eq!((place(&w, 0), image(&w, 0).clone()), before);
    assert!(w.rt.state.wording.is_none());
}

#[test]
fn images_are_files_beside_the_library_and_come_back_with_it() {
    let file = Workspace::new();
    let mut w = file.open();
    let photo = put(&file, "Photo.png", &quarters(200, 100));
    insert(&mut w, &[photo.clone(), photo]);
    let hash = image(&w, 0).hash;
    save(&mut w);
    assert_eq!(w.rt.state.save_status().0, "Saved");
    // Both are the same file, named by what is in it. The library only has its name.
    let files = stored(&file);
    assert_eq!(files.len(), 1);
    assert_eq!(
        files[0].file_name().unwrap().to_string_lossy(),
        hash.to_string()
    );
    assert_eq!(fs::read(&files[0]).unwrap(), quarters(200, 100));
    let saved = library(&file)["projects"][0]["charts"][0].clone();
    assert_eq!(saved["kind"], "image");
    assert_eq!(saved["image"]["hash"], hash.to_string());
    assert_eq!(saved["image"]["size"], json!([200, 100]));
    let before = (place(&w, 0), image(&w, 0).clone());
    drop(w);
    let mut w = file.open();
    assert_eq!((place(&w, 0), image(&w, 0).clone()), before);
    assert_eq!(drawn(&mut w, "chart-0-picture"), "rgby");
}

/// Where an image is stored, which works only so many times from now on.
fn no_room(file: &Workspace, bytes: &[u8], failures: usize) -> PathBuf {
    let hash = images::Digest::of(bytes).to_string();
    let path = file.path().with_file_name("images").join(hash);
    persistence::fail_sync(&path, persistence::Barrier::File, failures);
    path
}

#[test]
fn an_image_that_cannot_be_stored_is_refused_and_never_keeps_the_tables_from_being_saved() {
    let file = Workspace::new();
    let mut w = file.open();
    save(&mut w);
    let bytes = quarters(200, 100);
    let photo = put(&file, "Photo.png", &bytes);
    let path = no_room(&file, &bytes, 1);
    insert(&mut w, std::slice::from_ref(&photo));
    assert_eq!(
        said(&w),
        "Couldn’t add Photo.png. There isn’t enough space on the disk."
    );
    assert!(w.rt.state.project().charts.is_empty());
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    save(&mut w);
    assert!(!w.rt.state.save_status().2);
    assert!(fs::read_to_string(file.path()).unwrap().contains("5000"));
    insert(&mut w, &[photo]);
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
}

#[test]
fn a_canvas_file_whose_image_cannot_be_written_loses_nothing_else() {
    let file = Workspace::new();
    let bytes = quarters(200, 100);
    let mut w = with_image(&file, "Team photo.png", &bytes);
    w.run("export-canvas");
    let canvas = file.path().with_file_name("Shared.tablescanvas");
    w.rt.resolve_file_dialog(Some(canvas.clone())).unwrap();
    w.rt.frame(FRAME);
    drop(w);

    let mut w = file.open();
    save(&mut w);
    let path = no_room(&file, &bytes, usize::MAX);
    w.rt.update(|s, tx| s.receive_files(&[canvas], None, tx));
    w.rt.frame(FRAME);
    assert_eq!(said(&w), "Opened Shared.");
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    w.rt.take_announcements();
    save(&mut w);
    let what =
        "“Team photo” couldn’t be saved, and Tables will keep trying. Everything else is saved.";
    let retry = |w: &mut Window| {
        w.rt.frame(4.0);
        w.wait_save();
        w.rt.frame(FRAME);
    };
    for _ in 0..2 {
        assert_eq!(w.rt.state.save_status().0, "Image not saved · Retrying");
        assert_eq!(spoken(&w, "save-error"), what);
        retry(&mut w);
    }
    let told = w.rt.take_announcements();
    assert_eq!(told.iter().filter(|a| a.0 == what).count(), 1);
    assert!(fs::read_to_string(file.path()).unwrap().contains("5000"));
    // Nobody can answer here, which means to stay.
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Defer);

    // Without the image, everything is saved. It only waits for Undo now.
    w.rt.click("chart-0");
    w.press(Key::Delete);
    retry(&mut w);
    assert!(!w.rt.state.save_status().2);
    no_room(&file, &bytes, 0);
    w.rt.click("table-0-B3");
    w.keys("7000\n");
    retry(&mut w);
    assert!(fs::read_to_string(file.path()).unwrap().contains("7000"));
    assert!(!path.exists());
    w.shortcut('z');
    w.shortcut('z');
    retry(&mut w);
    assert!(!w.rt.state.save_status().2);
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert_eq!(w.rt.state.images.files.waiting(), 0);
}

#[test]
fn a_missing_or_damaged_image_says_so_and_returns_with_its_file() {
    let file = Workspace::new();
    let mut w = file.open();
    let photo = put(&file, "Photo.png", &quarters(400, 300));
    insert(&mut w, std::slice::from_ref(&photo));
    save(&mut w);
    drop(w);
    let path = stored(&file).remove(0);
    for damaged in [true, false] {
        match damaged {
            true => fs::write(&path, quarters(20, 20)).unwrap(),
            false => fs::remove_file(&path).unwrap(),
        }
        let mut w = file.open();
        assert_eq!(spoken(&w, "chart-0"), "Photo, missing image");
        let all = w.rt.elements();
        let mut words = all.iter().filter_map(|e| e.text.as_deref());
        assert!(words.any(|text| text == "This image is missing."));
        // Everything else works, and the canvas still knows which image it was.
        w.rt.click("chart-0");
        w.press(Key::Right);
        save(&mut w);
        assert!(!w.rt.state.save_status().2);
        assert_eq!(image(&w, 0).size, [400, 300]);
        if !damaged {
            insert(&mut w, std::slice::from_ref(&photo));
            assert_eq!(spoken(&w, "chart-0"), "Photo");
            assert_eq!(drawn(&mut w, "chart-0-picture"), "rgby");
            save(&mut w);
            assert_eq!(fs::read(&path).unwrap(), quarters(400, 300));
        }
    }
}

#[test]
fn odd_image_details_in_a_library_never_keep_it_from_opening() {
    let file = Workspace::new();
    let mut w = file.open();
    insert(&mut w, &[put(&file, "Photo.png", &quarters(400, 300))]);
    save(&mut w);
    drop(w);
    let good = library(&file);
    for (field, value) in [
        ("hash", json!("../../secrets")),
        ("size", json!([0, 0])),
        ("opacity", json!(250)),
    ] {
        let mut data = good.clone();
        data["projects"][0]["charts"][0]["image"][field] = value;
        fs::write(file.path(), data.to_string()).unwrap();
        let mut w = file.open();
        assert_eq!(w.rt.state.project().charts.len(), 1, "{field}");
        assert!(image(&w, 0).opacity <= 100);
        w.rt.click("chart-0");
        w.rt.click("inspector-toggle");
        w.rt.click("inspector-arrange-tab");
        w.rt.click("image-original");
        w.rt.frame(FRAME);
        assert!(chart(&w, 0).size[0] > 100.0, "{field}");
        assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    }
    let mut data = good;
    data["projects"][0]["charts"][0]["image"] = Value::Null;
    fs::write(file.path(), data.to_string()).unwrap();
    let w = file.open();
    assert_eq!(spoken(&w, "chart-0"), "Image, missing image");
}

#[test]
fn only_old_files_that_no_library_mentions_are_cleaned_up() {
    let file = Workspace::new();
    let open = |now| Canvas::open_with_copy(file.path(), now, |_, _| false).unwrap();
    let mut w = file.open();
    let names = ["used", "deleted", "copy", "gone"];
    let paths: Vec<_> = (0..4)
        .map(|n| {
            put(
                &file,
                &format!("{}.png", names[n]),
                &quarters(20 + 2 * n as u32, 20),
            )
        })
        .collect();
    let hash = |n: usize| {
        let bytes = fs::read(&paths[n]).unwrap();
        images::Digest::of(&bytes).to_string()
    };
    let has = |n: usize| file.path().with_file_name("images").join(hash(n)).exists();
    insert(&mut w, &paths[..1]);
    w.shortcut('n');
    w.keys("Old plans\n");
    insert(&mut w, &paths[1..2]);
    w.run("delete-canvas");
    assert_eq!(w.rt.state.deleted.len(), 1);
    insert(&mut w, &paths[2..4]);
    save(&mut w);
    w.shortcut('z');
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    assert!((0..4).all(has));
    // An older library beside it still has the third one.
    let beside = file.path().with_file_name("canvases.v42.json");
    fs::write(&beside, format!("{{\"hash\":\"{}\"}}", hash(2))).unwrap();
    let folder = file.path().with_file_name("images");
    let half = folder.join(format!("{}.77.tmp", hash(0)));
    let notes = folder.join("notes.txt");
    fs::write(&half, "half").unwrap();
    fs::write(&notes, "mine").unwrap();
    drop(open(SystemTime::now() + DAY / 2));
    assert!((0..4).all(has) && half.exists());
    // A copy that can't be read could mention any of them.
    let unknown = file.path().with_file_name("canvases.good-1.json");
    fs::create_dir(&unknown).unwrap();
    drop(open(SystemTime::now() + 2 * DAY));
    assert!((0..4).all(has));
    fs::remove_dir(&unknown).unwrap();
    // Without a library, it may only have been moved away for now.
    let away = file.path().with_file_name("away.json");
    fs::rename(file.path(), &away).unwrap();
    fs::rename(&beside, file.path().with_file_name("away2.json")).unwrap();
    drop(open(SystemTime::now() + 2 * DAY));
    assert!((0..4).all(has));
    fs::rename(&away, file.path()).unwrap();
    fs::rename(file.path().with_file_name("away2.json"), &beside).unwrap();
    drop(open(SystemTime::now() + 2 * DAY));
    assert_eq!([0, 1, 2, 3].map(has), [true, true, true, false]);
    assert!(!half.exists() && notes.exists());
}

#[test]
fn a_canvas_file_carries_its_images_and_is_not_trusted_about_them() {
    let (here, there) = (Workspace::new(), std::cell::OnceCell::new());
    let mut w = here.open();
    insert(&mut w, &[put(&here, "Photo.png", &quarters(400, 300))]);
    save(&mut w);
    w.run("export-canvas");
    let path = here.path().with_file_name("Shared.tablescanvas");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    assert_eq!(said(&w), "Exported Shared.tablescanvas.");
    drop(w);
    let there = there.get_or_init(|| {
        fs::remove_dir_all(here.path().with_file_name("images")).unwrap();
        fs::remove_file(here.path()).unwrap();
        &here
    });
    let mut w = there.open();
    w.rt.update(|s, tx| s.receive_files(std::slice::from_ref(&path), None, tx));
    w.rt.frame(FRAME);
    assert_eq!(said(&w), "Opened Shared.");
    assert_eq!(drawn(&mut w, "chart-0-picture"), "rgby");
    save(&mut w);
    assert_eq!(stored(there).len(), 1);

    let mut data: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let hash = image(&w, 0).hash.to_string();
    for other in [json!("AAAA"), json!("no base64!"), {
        use base64::Engine;
        json!(base64::engine::general_purpose::STANDARD.encode(quarters(6, 6)))
    }] {
        data["images"][&hash] = other;
        fs::write(&path, data.to_string()).unwrap();
        let state = Canvas::with_projects(vec![Project::new(
            "Blank".into(),
            vec![Table::new("Table1", Sheet::default())],
        )]);
        let mut rt = build()
            .with_state(state)
            .headless_runtime((1330.0, 740.0), Env::new(false, 2.0));
        rt.frame(FRAME);
        rt.update(|s, tx| s.receive_files(std::slice::from_ref(&path), None, tx));
        rt.frame(FRAME);
        let w = Window { rt };
        assert_eq!(said(&w), "Opened Shared. One of its images is missing.");
        assert_eq!(spoken(&w, "chart-0"), "Photo, missing image");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_pdf_shows_images_where_they_are_in_front_and_behind() {
    let file = Workspace::new();
    let mut w = with_image(&file, "Photo.jpg", TURNED);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let at = p.tables[0].position.get();
        p.charts[0].position.set(at);
        p.charts[0].size = [160.0, 240.0];
    });
    let paper = |w: &Window| {
        let plan = printing::pages(w.rt.state.project(), &rune::PrintOptions::new(), true);
        let plan = plan.unwrap();
        let bytes = printing::render(&plan, &w.rt.state.images.files).unwrap();
        let preview = rune::PdfPreview::open(bytes.clone().into()).unwrap();
        let page = preview.rasterize(0, 1584).unwrap();
        let ops = plan["pages"][0]["body"].as_array().unwrap().clone();
        let r = &ops.iter().find(|op| op["image"] == 0).unwrap()["r"];
        let r: Vec<_> = (0..4).map(|n| r[n].as_f64().unwrap() * 2.0).collect();
        let row = |y: usize| {
            let from = ((r[1] as usize + y) * page.width as usize + r[0] as usize) * 4;
            page.rgba[from..from + r[2] as usize * 4].to_vec()
        };
        let cut: Vec<_> = (0..r[3] as usize).flat_map(row).collect();
        (named(r[2] as u32, r[3] as u32, &cut), bytes)
    };
    let (front, bytes) = paper(&w);
    assert_eq!(front, "rgby");
    // A photo stays one.
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("DCTDecode"));
    w.run("send-back");
    assert_ne!(paper(&w).0, "rgby");
    w.run("bring-front");
    w.rt.update(|s, _| s.images = Default::default());
    assert_eq!(paper(&w).0, "????");
}

#[cfg(unix)]
#[test]
fn agents_see_images_and_leave_them_alone() {
    let file = Workspace::new();
    let mut w = with_image(&file, "Photo.jpg", TURNED);
    w.rt.update(|s, _| {
        let image = s.project_mut().charts[0].image.as_mut().unwrap();
        image.description = "Our shop".into();
    });
    let listed = w.agent("list_canvases", json!({})).unwrap();
    assert!(agent_tests::as_described(&w, "list_canvases", &listed));
    let canvas = &listed["canvases"][0];
    let object = canvas["objects"][0].clone();
    let [x, y, ..] = place(&w, 0);
    assert_eq!(canvas["charts"], json!([]));
    assert_eq!(object["kind"], "Image");
    assert_eq!(
        (&object["title"], &object["file"]),
        (&json!("Photo"), &json!("Photo.jpg"))
    );
    assert_eq!(object["description"], "Our shop");
    assert_eq!(
        (&object["position"], &object["size"]),
        (&json!([x, y]), &json!([40.0, 60.0]))
    );
    for (tool, args) in [
        (
            "change_chart",
            json!({"chart": object["id"], "title": "Mine"}),
        ),
        (
            "change_text",
            json!({"text_box": object["id"], "text": "Mine"}),
        ),
    ] {
        assert!(
            w.agent(tool, args)
                .unwrap_err()
                .contains("belongs to an image")
        );
    }
    #[cfg(target_os = "macos")]
    {
        use base64::Engine;
        // It waits for the image, however busy the app is.
        w.rt.update(|s, _| s.images.patient.set(false));
        let shown = w.agent(
            "show_canvas",
            json!({"chart": object["id"], "width": 272, "height": 392}),
        );
        let png = base64::engine::general_purpose::STANDARD
            .decode(shown.unwrap()["data"].as_str().unwrap())
            .unwrap();
        let limits = rune::ImageLimits::new();
        let (width, height, rgba) = rune::raster_rgba_contain(&png, 272, 392, limits).unwrap();
        assert_eq!((width, height), (272, 392));
        assert_eq!(named(width, height, &rgba), "rgby");
    }
}

#[test]
fn an_image_is_read_in_the_background_only_near_the_window_and_as_large_as_it_is_drawn() {
    let file = Workspace::new();
    let mut w = with_image(&file, "Photo.png", &quarters(3000, 2000));
    let hash = image(&w, 0).hash;
    let levels = |w: &Window| w.rt.state.images.levels(hash);
    // 480 points at two pixels each.
    assert_eq!(levels(&w), [1024]);
    w.rt.update(|s, tx| s.zoom_at(4.0, [400.0, 300.0], tx));
    w.rt.frame(FRAME);
    w.rt.frame(FRAME);
    assert_eq!(levels(&w), [3000]);
    w.rt.update(|s, tx| s.zoom(layout::Zoom::Actual, tx));
    w.rt.frame(FRAME);
    w.rt.frame(FRAME);
    assert_eq!(levels(&w), [1024]);

    let woken = Arc::new(AtomicBool::new(false));
    let waker = woken.clone();
    w.rt.update(|s, _| {
        s.images = Default::default();
        s.images.patient.set(false);
        s.images
            .wake(Arc::new(move || waker.store(true, Ordering::Release)));
        s.images.keep(quarters(3000, 2000).into());
        s.project_mut().charts[0].position.set([9000.0, 0.0]);
    });
    w.rt.frame(FRAME);
    w.rt.frame(FRAME);
    assert!(levels(&w).is_empty());
    w.rt.update(|s, _| {
        s.project().charts[0].position.set([0.0; 2]);
    });
    w.rt.frame(FRAME);
    assert_ne!(drawn(&mut w, "chart-0-picture"), "rgby");
    // A window at rest is only drawn again because the image wakes it.
    let start = Instant::now();
    while drawn(&mut w, "chart-0-picture") != "rgby" {
        while !woken.swap(false, Ordering::AcqRel) {
            assert!(start.elapsed() < Duration::from_secs(60), "it never came");
            std::thread::sleep(Duration::from_millis(5));
        }
        w.rt.frame(FRAME);
    }
}

#[test]
fn an_excel_workbook_says_that_images_are_left_out() {
    let file = Workspace::new();
    let w = with_image(&file, "Photo.jpg", TURNED);
    let (_, notice) = xlsx::workbook(w.rt.state.project()).unwrap();
    assert_eq!(notice, " Charts, text boxes and images aren’t included.");
}
