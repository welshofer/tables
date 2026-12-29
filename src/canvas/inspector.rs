//! Shared formatting commands in a compact toolbar and a contextual inspector.
use super::{
    Canvas, charts, controls, custom_formats, data_formats, formats, inspector_pages, numerals,
    organize, pivot, table_controls, view,
};
use crate::engine::{Format, HAlign, Tint, VAlign};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{Align, El, Icon, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Checkbox, ScrollBar};

pub(super) const WIDTH: f32 = 237.0;
static RIGHT_PANE: Icon = Icon::svg(
    "inspector",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="2.5" y="4" width="15" height="12" rx="2.5"/><path d="M12.25 4v12"/></svg>"#,
);
static TOP: Icon = Icon::svg(
    "align-top",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M3 3h14"/><rect x="4" y="6" width="3" height="11"/><rect x="9" y="6" width="3" height="8"/><rect x="14" y="6" width="3" height="5"/></svg>"#,
);
static MIDDLE: Icon = Icon::svg(
    "align-middle",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="3" y="3" width="3" height="14"/><rect x="8.5" y="5" width="3" height="10"/><rect x="14" y="7" width="3" height="6"/><path d="M1 10h18"/></svg>"#,
);
static BOTTOM: Icon = Icon::svg(
    "align-bottom",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M3 17h14"/><rect x="4" y="3" width="3" height="11"/><rect x="9" y="6" width="3" height="8"/><rect x="14" y="9" width="3" height="5"/></svg>"#,
);

pub(super) fn toggle(s: &Canvas, t: &Theme, compact: bool) -> El {
    let name = "Format";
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
        if self.inspector {
            self.end_size(true, tx);
            self.end_number_field(true, tx);
            self.end_custom_format(true, tx);
            self.end_range(false, tx);
            if matches!(
                self.renaming,
                Some(super::Rename::Axis(..) | super::Rename::AxisTitle(..))
            ) {
                self.end_rename(true);
                tx.blur();
            }
        }
        self.inspector = !self.inspector;
        // The fields of objects are in there.
        if self.wording.is_some() && !self.typing_words() {
            self.done_typing(tx);
        }
        self.go_on_typing(tx);
        self.changed();
        tx.instant();
    }
}

pub(super) fn quick_format(s: &Canvas, t: &Theme, compact: bool, alignment: bool) -> El {
    let p = s.project();
    let (i, pos) = (p.active.0, p.cell());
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
            let target = (p.id, p.tables[p.active.0].id, p.ranges());
            tx.popup_menu(formats::menu(s), "format", move |s: &mut Canvas, id, tx| {
                if let Some(id) = id {
                    let p = s.project();
                    if target != (p.id, p.tables[p.active.0].id, p.ranges()) {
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
    let (key, title, description, controls) = if !p.mixed.is_empty() {
        ("mixed-inspector", "Objects", format!("{} objects selected", p.object_selection().len()),
         text("Drag a selected object to move the selection. Arrow keys move one point, or ten with Shift.").w_full().wrap().font(font(13.0, 400.0)).color(t.muted))
    } else if let Some(i) = p.chosen_pivot() {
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
                .children(super::errors::panel(s, t))
                .child(super::references::panel(s, t))
        }));
        ("pivot-inspector", "Pivot Table", what, page)
    } else if p.curves().is_some() {
        let hint = "Curves of functions, such as x^2".to_owned();
        (
            "plot-inspector",
            "Function Plot",
            hint,
            charts::controls(s, t),
        )
    } else if p.words().is_some() {
        let hint = "Words beside your tables".to_owned();
        ("text-inspector", "Text", hint, charts::controls(s, t))
    } else if let Some(image) = p.image().and_then(|i| p.charts[i].image.as_ref()) {
        let pixels = image.pixels();
        ("image-inspector", "Image", pixels, charts::controls(s, t))
    } else if let Some(j) = p.chart {
        (
            "chart-inspector",
            "Chart",
            charts::source(s, j).map_or_else(
                || "Choose a data range".to_owned(),
                |(i, range)| {
                    let cells = p.charts[j].address(i, range);
                    format!("{}  ·  {cells}", p.tables[i].name)
                },
            ),
            charts::controls(s, t),
        )
    } else if p.selected.is_empty() {
        (
            "cell-inspector",
            "",
            format!("{}  ·  {}", p.tables[p.active.0].name, p.address()),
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
            "Table",
            name,
            table_controls::controls(s, t),
        )
    };
    #[cfg(target_os = "macos")]
    let notes = super::google::pivot_notes(s, t);
    #[cfg(not(target_os = "macos"))]
    let notes: Vec<El> = vec![];
    let controls = if inspector_pages::arranging(s) {
        inspector_pages::arrange(s, t)
    } else if p.locked_selection() {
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
                .child(match inspector_pages::kind(s) {
                    Some(kind) => inspector_pages::tabs(s, t, kind),
                    None if title.is_empty() => organize::tabs(s, t),
                    None => text(title).font(font(16.0, 650.0)).color(t.text),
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
                .children(notes)
                .child(controls)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .on_scroll_offset_state(Canvas::field_scrolled)
                .on_layout_tx(|s: &mut Canvas, rect, tx| {
                    s.field_geometry.viewport = rect;
                    tx.live_only();
                })
                .scroll_bar(&ui::kit(t)),
        )
}

fn cells(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let (i, pos) = (p.active.0, p.cell());
    let style = p.style();
    let current = p.results.format(i, pos);
    let section = |label| {
        text(label)
            .role("heading")
            .font(font(12.0, 550.0))
            .color(t.muted)
    };
    let rule = || el().w_full().h(1.0).my(8.0).fill(t.edge);
    let made = |key: &'static str, label: &str, w, state: Option<bool>| {
        let on = state == Some(true);
        let button = el()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .tab_always(true)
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
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.act(key, tx));
        match state {
            Some(on) => button.checked(on),
            None => button,
        }
    };
    // VoiceOver only calls those a switch that stay on.
    let button = |key, label: &str, w, on| made(key, label, w, Some(on));
    let action = |key, label: &str, w| made(key, label, w, None);
    let kind = data_formats::selected(s);
    let menu = match style.format {
        Format::Menu(own) if kind == "choices" => Some(own),
        _ => None,
    };
    let numeric = matches!(kind, "number" | "currency" | "percent");
    let options = col()
        .key("data-format-options")
        .w_full()
        .gap(8.0)
        .children(
            matches!(kind, "number" | "currency" | "date" | "fraction")
                .then(|| formats::style(current, t))
                .flatten(),
        )
        .children(
            (kind == "pattern:[h]:mm")
                .then(|| super::durations::panel(current, t))
                .flatten(),
        )
        .children(
            (kind == "numerals")
                .then(|| numerals::panel(current, t))
                .flatten(),
        )
        .children(super::number_options::controls(s, t))
        .children(custom_formats::panel(s, t))
        .children(
            (kind == "custom-format" && s.custom_format.is_none()).then(|| {
                ui::button(t, "edit-custom-format", "Edit Custom Number Format")
                    .w_full()
                    .tab_always(true)
                    .child(text("Edit Pattern…").font(font(12.0, 500.0)).color(t.text))
                    .on_press(Canvas::begin_custom_format)
            }),
        )
        .children(menu.map(|own| controls::list(s, own, t)))
        .children(
            (numeric || kind == "auto" || kind == "pattern:0.00E+00").then(|| {
                row()
                    .items_center()
                    .gap(6.0)
                    .child(section("Decimals").grow(1.0))
                    .child(
                        action("fewer-decimals", "−", 34.0)
                            .label("Fewer Decimals")
                            .help("Fewer Decimals")
                            .disabled(!s.available("fewer-decimals")),
                    )
                    .child(
                        action("more-decimals", "+", 34.0)
                            .label("More Decimals")
                            .help("More Decimals")
                            .disabled(!s.available("more-decimals")),
                    )
            }),
        )
        .children(numeric.then(|| data_formats::grouping(s, t)))
        .max_h(150.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_bar(&ui::kit(t));
    let align = view::alignment(style.align, &p.results.value(i, pos));
    let alignment = |key: &'static str, cmd: &'static str, label, glyph, on| {
        ui::icon_button(t, key, label, glyph, on)
            .size(28.0, 28.0)
            .tab_always(true)
            .checked(on)
            .help(s.command_tip(cmd))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.act(cmd, tx))
    };
    let horizontal = [
        ("left", "Align Left", &icons::LEFT, HAlign::Left),
        ("center", "Align Center", &icons::CENTER, HAlign::Center),
        ("right", "Align Right", &icons::RIGHT, HAlign::Right),
    ]
    .map(|(cmd, label, glyph, value)| {
        alignment(cmd, cmd, label, glyph, align == value).key(format!("cell-{cmd}"))
    });
    let vertical = [
        ("top", "Align Top", &TOP, VAlign::Top),
        ("middle", "Align Middle", &MIDDLE, VAlign::Middle),
        ("bottom", "Align Bottom", &BOTTOM, VAlign::Bottom),
    ]
    .map(|(key, label, glyph, value)| {
        alignment(
            key,
            key,
            label,
            glyph,
            style.valign.unwrap_or(VAlign::Middle) == value,
        )
    });
    let swatches = |fill| {
        let now = if fill { style.fill } else { style.color };
        let prefix = if fill { "fill" } else { "text" };
        let colors: Vec<_> = std::iter::once(None).chain(Tint::ALL.map(Some)).collect();
        let about = if fill { "Cell Fill" } else { "Text Color" };
        let colors = colors.chunks(5);
        col()
            .role("group")
            .label(about)
            .gap(9.0)
            .children(colors.map(|group| {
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
        .child(section("Data Format"))
        .child(data_formats::button(s, t))
        .child(options)
        .child(section("Alignment"))
        .child(
            row()
                .gap(6.0)
                .child(
                    ui::tool_group(t)
                        .role("group")
                        .label("Horizontal Alignment")
                        .children(horizontal),
                )
                .child(
                    ui::tool_group(t)
                        .role("group")
                        .label("Vertical Alignment")
                        .children(vertical),
                ),
        )
        .child(
            Checkbox::new(style.wrap)
                .label("Wrap Text")
                .on_toggle_tx(|s: &mut Canvas, tx: &mut Tx| s.act("wrap", tx))
                .build(&ui::kit(t))
                .key("wrap")
                .tab_always(true)
                .h(24.0),
        )
        .child(rule())
        .child(section("Text Color"))
        .child(swatches(false))
        .child(rule())
        .child(section("Cell Fill"))
        .child(swatches(true))
        .child(super::borders::panel(s, t))
        .child(rule())
        .child(
            row()
                .gap(6.0)
                .child(action("copy-style", "Copy Style", 99.0).help("Copy Style (⌥⌘C)"))
                .child({
                    let paste = action("paste-style", "Paste Style", 99.0);
                    match s.can_paste_style() {
                        true => paste.help("Paste Style (⌥⌘V)"),
                        false => paste
                            .disabled(true)
                            .opacity(0.45)
                            .help("Copy a style first."),
                    }
                }),
        )
        .child(action("clear-style", "Clear Formatting", 204.0))
        .child(rule())
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(section("Text Size").grow(1.0))
                .child(action("smaller", "−", 34.0).help("Smaller"))
                .child(
                    text(style.points().to_string())
                        .key("text-size")
                        .w(26.0)
                        .align(Align::Center)
                        .font(font(12.0, 500.0))
                        .color(t.text),
                )
                .child(action("bigger", "+", 34.0).help("Bigger")),
        )
        .child(
            row()
                .gap(6.0)
                .child(button("underline", "Underline", 88.0, style.underline))
                .child(button("strike", "Strikethrough", 110.0, style.strike)),
        )
        .children(super::dimensions::controls(s, t))
        .child(rule())
        .children(super::errors::panel(s, t))
        .child(super::references::panel(s, t))
}
