//! Each kind of object remembers its formatting or arrangement page for this app session.

use super::{Canvas, images, layers, locks, table_controls};
use crate::theme::{Theme, font};
use crate::ui;
use rune::{Color, Cursor, El, LiveRegion, Tx, col, el, row, text};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Table,
    Chart,
    Text,
    Shape,
    Plot,
    Image,
}

impl Kind {
    pub(super) const COUNT: usize = Self::Image as usize + 1;

    fn title(self) -> &'static str {
        match self {
            Self::Table => "Table",
            Self::Chart => "Chart",
            Self::Text => "Text",
            Self::Shape => "Shape",
            Self::Plot => "Plot",
            Self::Image => "Image",
        }
    }
}

pub(super) fn kind(s: &Canvas) -> Option<Kind> {
    let p = s.project();
    match p.chart {
        Some(i) if p.charts[i].shape.is_some() => Some(Kind::Shape),
        Some(_) if p.words().is_some() => Some(Kind::Text),
        Some(_) if p.curves().is_some() => Some(Kind::Plot),
        Some(_) if p.image().is_some() => Some(Kind::Image),
        Some(_) => Some(Kind::Chart),
        None => (!p.selected.is_empty()).then_some(Kind::Table),
    }
}

pub(super) fn arranging(s: &Canvas) -> bool {
    kind(s).is_some_and(|kind| s.inspector_arrange[kind as usize])
}

impl Canvas {
    fn inspector_page(&mut self, expected: Kind, arrange: bool, tx: &mut Tx) {
        if kind(self) != Some(expected)
            || self.pressing
            || self.panning
            || self.resizing.is_some()
            || self.pull.is_some()
            || self.moving.is_some()
            || !self.drag_origins.is_empty()
        {
            return;
        }
        self.end_size(true, tx);
        self.end_caption(true);
        self.finish(true, tx);
        if self.inspector_arrange[expected as usize] != arrange {
            self.inspector_arrange[expected as usize] = arrange;
            let title = if arrange { "Arrange" } else { expected.title() };
            tx.announce(format!("{title} tab selected."), LiveRegion::Polite);
        }
        tx.instant();
    }
}

pub(super) fn tabs(s: &Canvas, t: &Theme, kind: Kind) -> El {
    let tab = |key: &'static str, label: &'static str, second: bool| {
        let on = s.inspector_arrange[kind as usize] == second;
        el().key(key)
            .role("tab")
            .label(label)
            .checked(on)
            .focusable(true)
            .tab_always(true)
            .press_on_return()
            .grow(1.0)
            .h(26.0)
            .center()
            .radius(5.0)
            .fill(if on { t.bg } else { Color::TRANSPARENT })
            .cursor(Cursor::Pointer)
            .child(
                text(label)
                    .font(font(12.0, if on { 600.0 } else { 500.0 }))
                    .color(if on { t.text } else { t.muted }),
            )
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.inspector_page(kind, second, tx))
    };
    row()
        .key("inspector-tabs")
        .role("tablist")
        .label("Format Inspector")
        .w_full()
        .h(30.0)
        .px(2.0)
        .gap(2.0)
        .items_center()
        .radius(7.0)
        .fill(t.field)
        .child(tab("inspector-object-tab", kind.title(), false))
        .child(tab("inspector-arrange-tab", "Arrange", true))
}

pub(super) fn arrange(s: &Canvas, t: &Theme) -> El {
    if s.project().locked_selection() {
        return locks::controls(t);
    }
    let button = |id: &'static str, title: &'static str| {
        ui::button(t, id, title)
            .w_full()
            .h(30.0)
            .center()
            .tab_always(true)
            .press_on_return()
            .help(s.command_tip(id))
            .child(text(title).font(font(12.0, 500.0)).color(t.text))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.act(id, tx))
    };
    let order = layers::ITEMS
        .into_iter()
        .filter(|(_, id)| s.available(id))
        .map(|(title, id)| button(id, title));
    let mut page = col()
        .key("object-arrange")
        .w_full()
        .gap(8.0)
        .children(s.available("lock").then(|| button("lock", "Lock")))
        .children(order);
    if s.project().chart.is_none() {
        page = page
            .child(el().w_full().h(1.0).fill(t.edge).my(8.0))
            .child(table_controls::arrange(s, t));
    }
    page.children(images::arrange(s, t))
}
