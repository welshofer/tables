//! Shared formatting commands in a compact toolbar and a contextual inspector.
use super::{
    Canvas, charts, controls, custom_formats, formats, numerals, organize, pivot, table_controls,
    view,
};
use crate::engine::{Format, HAlign, Tint, VAlign};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{Align, El, Icon, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::ScrollBar;

pub(super) const WIDTH: f32 = 237.0;
static RIGHT_PANE: Icon = Icon::svg(
    "inspector",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="2.5" y="4" width="15" height="12" rx="2.5"/><path d="M12.25 4v12"/></svg>"#,
);

pub(super) fn toggle(s: &Canvas, t: &Theme, compact: bool) -> El {
    let name = if s.project().chosen_pivot().is_some() {
        "Pivot"
    } else if s.project().words().is_some() {
        "Text"
    } else if s.project().chart.is_some() {
        "Chart"
    } else if s.project().selected.is_empty() {
        "Format"
    } else {
        "Arrange"
    };
    let ink = if s.inspector { t.accent } else { t.text };
    let mut button = row()
        .key("inspector-toggle")
        .role("button")
        .label(format!("{name} Inspector"))
        .checked(s.inspector)
        .help(s.command_tip("inspector"))
        .focusable(true)
        .tab_always(true)
        .h(30.0)
        .px(7.0)
        .items_center()
        .gap(5.0)
        .radius(7.0)
        .hover(t.hover)
        .press(t.press)
        .preserve_focus_on_press(s.is_typing())
        .child(icon(&RIGHT_PANE, 19.0).color(ink))
        .on_press(Canvas::toggle_inspector);
    if s.inspector {
        button = button.fill(t.accent.alpha(0.12));
    }
    if !compact {
        button = button.child(text(name).font(font(13.0, 550.0)).color(ink));
    }
    button
}

impl Canvas {
    pub(super) fn toggle_inspector(&mut self, tx: &mut Tx) {
        self.inspector = !self.inspector;
        self.go_on_typing(tx);
        self.changed();
        tx.instant();
    }
}

pub(super) fn quick_format(s: &Canvas, t: &Theme, compact: bool, alignment: bool) -> El {
    let p = s.project();
    let (i, pos) = p.active;
    let style = p.style();
    let align = view::alignment(style.align, &p.results.value(i, pos));
    // The cells of a pivot table look like the ones they come from.
    let fixed = p.in_pivot();
    let dim = |button: El| match fixed {
        true => button.disabled(true).opacity(0.45),
        false => button,
    };
    let cmd = |id: &'static str, label, glyph, on| {
        let button = ui::icon_button(t, id, label, glyph, on)
            .tab_always(true)
            .checked(on)
            .help(s.command_tip(id));
        dim(button.on_press(move |s: &mut Canvas, tx: &mut Tx| s.act(id, tx)))
    };
    let format = ui::format_button(t, p.results.format(i, pos), compact).on_press(
        |s: &mut Canvas, tx: &mut Tx| {
            let p = s.project();
            let target = (p.id, p.tables[p.active.0].id, p.range());
            tx.popup_menu(formats::menu(s), "format", move |s: &mut Canvas, id, tx| {
                if let Some(id) = id {
                    let p = s.project();
                    if target != (p.id, p.tables[p.active.0].id, p.range()) {
                        s.refuse("The selection changed. Choose the format again.", tx);
                        return;
                    }
                    s.act(id, tx);
                } else if let Some(place) = s.editing {
                    tx.focus(place.key(), true);
                } else {
                    s.go_on_typing(tx);
                }
            });
        },
    );
    let type_tools = ui::tool_group(t)
        .child(cmd("bold", "Bold", &icons::BOLD, style.bold))
        .child(cmd("italic", "Italic", &icons::ITALIC, style.italic));
    let alignment_tools = ui::tool_group(t)
        .child(cmd(
            "left",
            "Align Left",
            &icons::LEFT,
            align == HAlign::Left,
        ))
        .child(cmd(
            "center",
            "Align Center",
            &icons::CENTER,
            align == HAlign::Center,
        ))
        .child(cmd(
            "right",
            "Align Right",
            &icons::RIGHT,
            align == HAlign::Right,
        ));
    row()
        .items_center()
        .gap(8.0)
        .child(ui::tool_group(t).child(dim(format.tab_always(true).press_on_return())))
        .child(type_tools)
        .children(alignment.then_some(alignment_tools))
}

pub(super) fn panel(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let (key, title, description, controls) = if let Some(i) = p.chosen_pivot() {
        let source = p.pivot_source(i).map(|i| &p.tables[i].name);
        let what = source.map_or_else(String::new, |name| format!("Summary of {name}"));
        let rule = || el().w_full().h(1.0).fill(t.edge).mt(4.0).mb(16.0);
        let table = p.selected.first().map(|_| table_controls::controls(s, t));
        let page = pivot::options::page(s, i, t);
        let page = page.children(
            p.selected
                .is_empty()
                .then(|| super::dimensions::controls(s, t))
                .flatten(),
        );
        let page = page.children(table.map(|table| col().w_full().child(rule()).child(table)));
        let page = page.children(p.cells_selected().then(|| {
            col()
                .w_full()
                .child(rule())
                .child(super::references::panel(s, t))
        }));
        ("pivot-inspector", "Pivot Table", what, page)
    } else if p.words().is_some() {
        let hint = "Words beside your tables".to_owned();
        ("text-inspector", "Text", hint, charts::controls(s, t))
    } else if let Some(j) = p.chart {
        (
            "chart-inspector",
            "Chart",
            charts::source(s, j).map_or_else(
                || "Choose a data range".to_owned(),
                |(i, range)| format!("{}  ·  {range}", p.tables[i].name),
            ),
            charts::controls(s, t),
        )
    } else if p.selected.is_empty() {
        (
            "cell-inspector",
            "",
            format!("{}  ·  {}", p.tables[p.active.0].name, p.range()),
            match s.organizing {
                true => organize::page(s, t),
                false => cells(s, t),
            },
        )
    } else {
        let name = match p.selected.as_slice() {
            [i] => p.tables[*i].name.clone(),
            indices => format!("{} tables selected", indices.len()),
        };
        (
            "table-inspector",
            "Arrange",
            name,
            table_controls::controls(s, t),
        )
    };
    let controls = if p.locked_selection() {
        super::locks::controls(t)
    } else {
        controls
    };
    row()
        .key("inspector-content")
        .role("toolbar")
        .label("Inspector")
        .focusable(true)
        .w(WIDTH)
        .h_full()
        .fill(t.bg)
        .child(el().w(1.0).h_full().fill(t.edge))
        .child(
            col()
                .key(key)
                .w(WIDTH - 1.0)
                .h_full()
                .px(16.0)
                .py(18.0)
                .child(match title {
                    "" => organize::tabs(s, t),
                    _ => text(title).font(font(16.0, 650.0)).color(t.text),
                })
                .child(
                    text(description)
                        .w_full()
                        .truncate_fade()
                        .font(font(12.0, 450.0))
                        .color(t.muted)
                        .mt(4.0)
                        .mb(20.0),
                )
                .child(controls)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_bar(&ui::kit(t)),
        )
}

fn cells(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let (i, pos) = p.active;
    let style = p.style();
    let current = p.results.format(i, pos);
    let section = |label| text(label).font(font(12.0, 550.0)).color(t.muted);
    let rule = || el().w_full().h(1.0).my(8.0).fill(t.edge);
    let button = |key: &'static str, label: &str, w, on| {
        el().key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .checked(on)
            .size(w, 30.0)
            .center()
            .radius(6.0)
            .fill(if on { t.accent.alpha(0.13) } else { t.field })
            .hover(t.hover)
            .press(t.press)
            .child(
                text(label)
                    .font(font(12.0, 500.0))
                    .color(if on { t.accent } else { t.text }),
            )
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.act(key, tx))
    };
    let formats = [
        ("auto", "Auto", Format::Auto),
        ("number", "Number", Format::Number),
        ("currency", "Currency", Format::Currency),
        ("percent", "Percent", Format::Percent),
        ("date", "Date", Format::Date),
        ("text", "Text", Format::Text),
        ("checkbox", "Checkbox", Format::Checkbox),
        ("rating", "Rating", Format::Rating),
        ("fraction", "Fraction", Format::Number),
        ("numerals", "Numeral", Format::Number),
        ("stepper", "Stepper", Format::Number),
        ("custom-format", "Custom", Format::Number),
        ("slider", "Slider", Format::Number),
    ];
    let menu = match style.format {
        Format::Menu(own) => Some(own),
        _ => None,
    };
    let options = formats.iter().map(|&(id, name, f)| {
        let on = match id {
            "custom-format" => s.custom_format.is_some() || custom_formats::own(current),
            "fraction" => formats::fractional(current) && s.custom_format.is_none(),
            "numerals" => {
                crate::engine::numeral::Numeral::of(current).is_some() && s.custom_format.is_none()
            }
            "stepper" => style
                .control
                .is_some_and(|c| c.kind() == crate::engine::NumericKind::Stepper),
            "slider" => style
                .control
                .is_some_and(|c| c.kind() == crate::engine::NumericKind::Slider),
            _ => {
                f == current.kind()
                    && !formats::fractional(current)
                    && crate::engine::numeral::Numeral::of(current).is_none()
                    && s.custom_format.is_none()
                    && !custom_formats::own(current)
            }
        };
        (
            id,
            name,
            menu.is_none() && on && (matches!(id, "stepper" | "slider") || style.control.is_none()),
        )
    });
    let options: Vec<_> = options
        .chain([("choices", "Menu", menu.is_some())])
        .collect();
    let options = options.chunks(3).map(|group| {
        let buttons = group
            .iter()
            .map(|&(id, name, on)| button(id, name, 64.0, on));
        row().gap(6.0).children(buttons)
    });
    let swatches = |fill| {
        let now = if fill { style.fill } else { style.color };
        let prefix = if fill { "fill" } else { "text" };
        let colors: Vec<_> = std::iter::once(None).chain(Tint::ALL.map(Some)).collect();
        col().gap(9.0).children(colors.chunks(5).map(|group| {
            row().gap(16.0).children(group.iter().map(|&tint| {
                let name = tint.map_or_else(|| "default".to_owned(), Tint::name);
                ui::tint_button(t, fill, now, tint)
                    .key(format!("{prefix}-{name}"))
                    .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                        s.restyle(
                            |st| {
                                if fill {
                                    st.fill = tint;
                                } else {
                                    st.color = tint;
                                }
                            },
                            tx,
                        )
                    })
            }))
        }))
    };
    col()
        .w_full()
        .gap(8.0)
        .child(section("Data format"))
        .children(options)
        .children(
            style
                .control
                .is_none()
                .then(|| formats::style(current, t))
                .flatten(),
        )
        .children(numerals::panel(current, t))
        .children(numerals::panel(current, t))
        .children(super::number_options::controls(s, t))
        .children(custom_formats::panel(s, t))
        .children(menu.map(|own| controls::list(s, own, t)))
        .child(
            row()
                .items_center()
                .mt(4.0)
                .gap(6.0)
                .child(section("Decimals").grow(1.0))
                .child(
                    button("fewer-decimals", "−", 34.0, false)
                        .help("Fewer Decimals")
                        .disabled(!s.available("fewer-decimals")),
                )
                .child(
                    button("more-decimals", "+", 34.0, false)
                        .help("More Decimals")
                        .disabled(!s.available("more-decimals")),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .child(button(
                    "top",
                    "Top",
                    40.0,
                    style.valign == Some(VAlign::Top),
                ))
                .child(button(
                    "middle",
                    "Middle",
                    52.0,
                    style.valign.unwrap_or(VAlign::Middle) == VAlign::Middle,
                ))
                .child(button(
                    "bottom",
                    "Bottom",
                    52.0,
                    style.valign == Some(VAlign::Bottom),
                ))
                .child(button("wrap", "Wrap", 42.0, style.wrap).help("Wrap Text")),
        )
        .child(rule())
        .child(section("Text color"))
        .child(swatches(false))
        .child(rule())
        .child(section("Cell fill"))
        .child(swatches(true))
        .child(rule())
        .child(
            row()
                .gap(6.0)
                .child(button("copy-style", "Copy style", 99.0, false).help("Copy Style (⌥⌘C)"))
                .child({
                    let paste = button("paste-style", "Paste style", 99.0, false);
                    match s.can_paste_style() {
                        true => paste.help("Paste Style (⌥⌘V)"),
                        false => paste
                            .disabled(true)
                            .opacity(0.45)
                            .help("Copy a style first"),
                    }
                }),
        )
        .child(button("clear-style", "Clear formatting", 204.0, false))
        .child(rule())
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(section("Text size").grow(1.0))
                .child(button("smaller", "−", 34.0, false).help("Smaller"))
                .child(
                    text(style.points().to_string())
                        .key("text-size")
                        .w(26.0)
                        .align(Align::Center)
                        .font(font(12.0, 500.0))
                        .color(t.text),
                )
                .child(button("bigger", "+", 34.0, false).help("Bigger")),
        )
        .child(
            row()
                .gap(6.0)
                .child(button("underline", "Underline", 88.0, style.underline))
                .child(button("strike", "Strikethrough", 110.0, style.strike)),
        )
        .children(super::dimensions::controls(s, t))
        .child(rule())
        .child(super::references::panel(s, t))
}
