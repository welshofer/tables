use super::{Canvas, Table, menus::Row};
use crate::engine::{
    Pos, Rect, Tint,
    borders::{self, Border, Line},
};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{El, LiveRegion, PopupItem, PopupMenu, Shape, StrokeStyle, Tx, icon, text};

pub(super) const MENU: &[Row] = &[
    Row::Do("Outline", "border:outline", ""),
    Row::Do("Inside", "border:inside", ""),
    Row::Do("All", "border:all", ""),
    Row::Line,
    Row::Do("Top", "border:top", ""),
    Row::Do("Right", "border:right", ""),
    Row::Do("Bottom", "border:bottom", ""),
    Row::Do("Left", "border:left", ""),
    Row::Do("None", "border:none", ""),
    Row::Line,
    Row::Do("Thin", "border:line:Thin", ""),
    Row::Do("Thick", "border:line:Thick", ""),
    Row::Do("Dashed", "border:line:Dashed", ""),
    Row::Line,
    Row::Do("Gray", "border:color:Gray", ""),
    Row::Do("Red", "border:color:Red", ""),
    Row::Do("Orange", "border:color:Orange", ""),
    Row::Do("Yellow", "border:color:Yellow", ""),
    Row::Do("Green", "border:color:Green", ""),
    Row::Do("Teal", "border:color:Teal", ""),
    Row::Do("Blue", "border:color:Blue", ""),
    Row::Do("Purple", "border:color:Purple", ""),
    Row::Do("Pink", "border:color:Pink", ""),
];

#[derive(Clone, Copy)]
pub(super) struct Options {
    pub line: Line,
    pub color: Tint,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            line: Line::Thin,
            color: Tint::Gray,
        }
    }
}

impl Options {
    pub(super) fn checked(self, id: &str) -> bool {
        id == format!("border:line:{:?}", self.line)
            || id == format!("border:color:{}", self.color.name())
    }
}

pub(super) fn panel(s: &Canvas, t: &Theme) -> El {
    let label = format!("Borders: {:?}, {}", s.border.line, s.border.color.name());
    ui::button(t, "cell-borders", &format!("Cell {label}"))
        .w_full()
        .px(10.0)
        .fill(t.field)
        .tab_always(true)
        .press_on_return()
        .child(text(label).font(font(12.0, 500.0)).color(t.text).grow(1.0))
        .child(icon(&icons::CHEVRON, 14.0).color(t.muted))
        .on_press(|s: &mut Canvas, tx: &mut Tx| {
            if !s.finish_command(tx) {
                return;
            }
            let p = s.project();
            let target = (p.id, p.tables[p.active.0].id, p.ranges());
            let menu = MENU.iter().fold(PopupMenu::new(), |m, r| match *r {
                Row::Do(title, id, _) => m.item(
                    PopupItem::new(id, title)
                        .checked(s.border.checked(id))
                        .enabled(s.available(id)),
                ),
                _ => m.separator(),
            });
            tx.popup_menu(menu, "cell-borders", move |s: &mut Canvas, id, tx| {
                let Some(id) = id else { return };
                let p = s.project();
                if target != (p.id, p.tables[p.active.0].id, p.ranges()) {
                    s.notice = Some("The selection changed. Choose the borders again.");
                    tx.announce(s.notice.unwrap(), LiveRegion::Assertive);
                    return;
                }
                s.act(id, tx);
            });
        })
}

impl Table {
    /// Draws lines around these cells or between them.
    fn border(&mut self, range: Rect, kind: &str, border: Border) {
        let merges = self.merges.clone();
        let cols: Vec<_> = self
            .visible_cols()
            .filter(|c| (range.min.col..=range.max.col).contains(c))
            .collect();
        let rows: Vec<_> = self
            .visible_rows()
            .filter(|r| (range.min.row..=range.max.row).contains(r))
            .collect();
        let (Some(&left), Some(&right), Some(&top), Some(&bottom)) =
            (cols.first(), cols.last(), rows.first(), rows.last())
        else {
            return;
        };
        self.restyle_cells(
            Rect::new(Pos::new(left, top), Pos::new(right, bottom)),
            |style, at| {
                let area = merges.area(at);
                let outside = [
                    area.min.row <= top,
                    area.max.col >= right,
                    area.max.row >= bottom,
                    area.min.col <= left,
                ];
                for (side, &outer) in outside.iter().enumerate() {
                    let on = match kind {
                        "outline" => outer,
                        "inside" => !outer,
                        "all" | "none" => true,
                        _ => ["top", "right", "bottom", "left"][side] == kind && outer,
                    };
                    if on {
                        style.borders[side] = Some(border);
                    }
                }
            },
        );
    }
}

impl Canvas {
    pub(super) fn border(&mut self, id: &str, tx: &mut Tx) {
        if !self.finish_command(tx) || self.is_fixed(tx) || !self.project().cells_selected() {
            return;
        }
        if let Some(line) = id.strip_prefix("border:line:") {
            self.border.line = match line {
                "Thin" => Line::Thin,
                "Thick" => Line::Thick,
                "Dashed" => Line::Dashed,
                _ => return,
            };
            tx.instant();
            return;
        }
        if let Some(color) = id.strip_prefix("border:color:") {
            if let Ok(color) = Tint::try_from(color.to_owned()) {
                self.border.color = color;
            }
            tx.instant();
            return;
        }
        let Some(kind) = id.strip_prefix("border:") else {
            return;
        };
        if !matches!(
            kind,
            "outline" | "inside" | "all" | "top" | "right" | "bottom" | "left" | "none"
        ) {
            return;
        }
        let options = self.border;
        let p = self.project_mut();
        let parts = p.ranges();
        let table = &mut p.tables[p.active.0];
        let border = Border {
            line: if kind == "none" {
                Line::None
            } else {
                options.line
            },
            color: options.color,
            order: borders::next_order(&table.sheet),
        };
        for r in parts {
            table.border(r, kind, border);
        }
        p.recalculate();
        self.changed();
        tx.instant();
    }
}

type Neighbors = [Vec<u32>; 2];

pub(super) fn neighbors(table: &Table) -> Neighbors {
    [
        table.visible_cols().collect(),
        table.visible_rows().collect(),
    ]
}

pub(super) fn resolved(table: &Table, at: Pos, neighbors: &Neighbors) -> [Option<Border>; 4] {
    let around = |v: &Vec<u32>, at| {
        let i = v.binary_search(&at).unwrap();
        (i.checked_sub(1).map(|i| v[i]), v.get(i + 1).copied())
    };
    let (cols, rows) = (around(&neighbors[0], at.col), around(&neighbors[1], at.row));
    // A summary row between them keeps two rows apart.
    let touches = |r: &u32| table.summaries(*r) == table.summaries(at.row);
    let near = [
        rows.0.filter(touches).map(|r| Pos::new(at.col, r)),
        cols.1.map(|c| Pos::new(c, at.row)),
        rows.1.filter(touches).map(|r| Pos::new(at.col, r)),
        cols.0.map(|c| Pos::new(c, at.row)),
    ];
    shared(table, at, near)
}

fn shared(table: &Table, at: Pos, near: [Option<Pos>; 4]) -> [Option<Border>; 4] {
    let area = table.area(at);
    let own = table.sheet.style(area.min).borders;
    std::array::from_fn(|side| {
        let near = near[side].map(|p| table.area(p));
        if near == Some(area) {
            return None;
        }
        let other = near.and_then(|near| table.sheet.style(near.min).borders[(side + 2) % 4]);
        own[side].into_iter().chain(other).max_by_key(|b| b.order)
    })
}

/// In a file, hidden rows still separate their neighbors. Don't copy a line to an
/// otherwise empty cell across a gap, or it can join two independent regions.
pub(super) fn for_excel(table: &Table, at: Pos) -> [Option<Border>; 4] {
    let near = [(0, -1), (1, 0), (0, 1), (-1, 0)].map(|(dx, dy)| {
        let p = Pos::new(
            at.col.checked_add_signed(dx)?,
            at.row.checked_add_signed(dy)?,
        );
        (table.in_grid(p) && table.area(p).is_single()).then_some(p)
    });
    let own = table.sheet.style(at).borders;
    let lines = shared(table, at, near);
    std::array::from_fn(|side| {
        own[side]?;
        let line = lines[side].filter(|b| b.line != Line::None)?;
        Some(Border { order: 0, ..line })
    })
}

pub(super) fn paint(
    mut shape: Shape,
    table: &Table,
    at: Pos,
    neighbors: &Neighbors,
    [x, y, w, h]: [f32; 4],
    t: &Theme,
) -> Shape {
    let points = [
        ([x, y], [x + w, y]),
        ([x + w, y], [x + w, y + h]),
        ([x, y + h], [x + w, y + h]),
        ([x, y], [x, y + h]),
    ];
    for (border, (a, b)) in resolved(table, at, neighbors).into_iter().zip(points) {
        let Some(border) = border.filter(|b| b.line != Line::None) else {
            continue;
        };
        let mut style = StrokeStyle::new().with_cap(rune::LineCap::Butt);
        if border.line == Line::Dashed {
            style = style.with_dash_array([6.0, 4.0]);
        }
        let width = if border.line == Line::Thick { 3.0 } else { 1.0 };
        shape = shape.stroke_styled(vec![a, b], false, width, style, t.ink(border.color));
    }
    shape
}
