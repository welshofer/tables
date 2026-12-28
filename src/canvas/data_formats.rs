use super::{Canvas, custom_formats, formats, menus::Row};
use crate::engine::{Format, NumericKind, pattern::Pattern};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{El, LiveRegion, PopupItem, PopupMenu, Tx, icon, text};
use rune_kit::Checkbox;

const MENU: &[Row] = &[
    Row::Do("Automatic", "auto", ""),
    Row::Line,
    Row::Do("Number", "number", ""),
    Row::Do("Currency", "currency", ""),
    Row::Do("Percentage", "percent", ""),
    Row::Do("Fraction", "fraction", ""),
    Row::Do("Numeral System", "numerals", ""),
    Row::Do("Scientific", "pattern:0.00E+00", ""),
    Row::Line,
    Row::Do("Date & Time", "date", ""),
    Row::Do("Duration", "pattern:[h]:mm", ""),
    Row::Line,
    Row::Do("Text", "text", ""),
    Row::Do("Custom", "custom-format", ""),
    Row::Line,
    Row::Do("Checkbox", "checkbox", ""),
    Row::Do("Star Rating", "rating", ""),
    Row::Do("Pop-Up Menu", "choices", ""),
    Row::Do("Stepper", "stepper", ""),
    Row::Do("Slider", "slider", ""),
];

pub(super) fn selected(s: &Canvas) -> &'static str {
    let p = s.project();
    let f = p.results.format(p.active.0, p.active.1);
    if s.custom_format.is_some() {
        return "custom-format";
    }
    if matches!(p.style().format, Format::Menu(_)) {
        return "choices";
    }
    if let Some(control) = p.style().control {
        return match control.kind() {
            NumericKind::Stepper => "stepper",
            NumericKind::Slider => "slider",
        };
    }
    kind(f)
}

fn kind(f: Format) -> &'static str {
    if crate::engine::numeral::Numeral::of(f).is_some() {
        return "numerals";
    }
    if formats::fractional(f) {
        return "fraction";
    }
    if formats::scientific(f) {
        return "pattern:0.00E+00";
    }
    if matches!(f, Format::Custom(p) if matches!(p.text(), "[h]:mm" | "[h]:mm:ss")) {
        return "pattern:[h]:mm";
    }
    if let Format::Custom(pat) = f
        && custom_formats::own(f)
        && f.kind() != Format::Percent
        && !f.currency().contains(|c| "$€£¥₹₩₽₺₪₫₴₦₱฿".contains(c))
        && pat.text().replace("#,##", "") != "0.######"
        && !formats::NUMBERS.iter().any(|r| {
            matches!(r,
            Row::Do(_, id, _) if id.strip_prefix("pattern:").is_some_and(|p|
                p.replace("#,##", "") == pat.text().replace("#,##", "")))
        })
    {
        return "custom-format";
    }
    match f.kind() {
        Format::Auto => "auto",
        Format::Number => "number",
        Format::Currency => "currency",
        Format::Percent => "percent",
        Format::Date => "date",
        Format::Text => "text",
        Format::Checkbox => "checkbox",
        Format::Rating => "rating",
        Format::Menu(_) => "choices",
        Format::Custom(_) => "custom-format",
    }
}

pub(super) fn button(s: &Canvas, t: &Theme) -> El {
    let id = selected(s);
    let name = MENU
        .iter()
        .find_map(|r| match *r {
            Row::Do(name, key, _) if key == id => Some(name),
            _ => None,
        })
        .unwrap();
    ui::button(t, "data-format", &format!("Data Format: {name}"))
        .w_full()
        .tab_always(true)
        .press_on_return()
        .child(text(name).font(font(12.0, 500.0)).color(t.text).grow(1.0))
        .child(icon(&icons::CHEVRON, 14.0).color(t.muted))
        .on_press(|s: &mut Canvas, tx: &mut Tx| {
            if !s.finish_command(tx) {
                return;
            }
            let chosen = selected(s);
            let menu = MENU.iter().fold(PopupMenu::new(), |m, r| match *r {
                Row::Do(title, id, _) => m.item(
                    PopupItem::new(id, title)
                        .checked(id == chosen)
                        .enabled(s.available(id)),
                ),
                _ => m.separator(),
            });
            show(s, menu, "data-format", tx);
        })
}

fn show(s: &Canvas, menu: PopupMenu, anchor: &'static str, tx: &mut Tx) {
    let p = s.project();
    let target = (p.id, p.tables[p.active.0].id, p.range());
    tx.popup_menu(menu, anchor, move |s: &mut Canvas, id, tx| {
        let Some(id) = id else {
            return;
        };
        let p = s.project();
        if target != (p.id, p.tables[p.active.0].id, p.range()) {
            s.notice = Some("The selection changed. Choose the format again.");
            tx.announce(s.notice.unwrap(), LiveRegion::Assertive);
            return;
        }
        s.act(id, tx);
        if !matches!(id, "stepper" | "slider" | "custom-format") {
            s.restyle(|style| style.control = None, tx);
        }
    });
}

pub(super) fn grouping(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let f = p.results.format(p.active.0, p.active.1);
    let on = pattern(f).text().contains("#,##")
        || (f == Format::Percent && p.style().decimals.is_some());
    Checkbox::new(on)
        .label("Thousands Separator")
        .on_toggle_tx(move |s: &mut Canvas, tx: &mut Tx| {
            s.restyle_with(
                |style, f| {
                    if matches!(kind(f), "number" | "currency" | "percent")
                        && !matches!(style.format, Format::Menu(_))
                        && style.control.is_none()
                    {
                        style.format = Format::Custom(pattern(f).with_grouping(!on));
                    }
                },
                tx,
            );
        })
        .build(&ui::kit(t))
        .key("thousands-separator")
        .tab_always(true)
        .h(24.0)
}

fn pattern(f: Format) -> Pattern {
    match f {
        Format::Custom(p) => p,
        Format::Currency => Pattern::new("\"$\"#,##0.00"),
        Format::Percent => Pattern::new("0.##%"),
        _ => Pattern::new("#,##0.######"),
    }
}
