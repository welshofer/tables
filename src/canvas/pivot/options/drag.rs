use super::{Group, Measure, Opened, Part, Pivot, STALE, ShowAs};
use crate::canvas::{Canvas, filters::Keep};
use crate::engine::Value;
use crate::theme::Theme;
use rune::{Cursor, DragPayload, El, LiveRegion, PopupItem, PopupMenu, ScrollPos, Tx, col, el};
use std::rc::Rc;
use uuid::Uuid;

#[derive(Clone, Copy)]
struct Field {
    project: Uuid,
    table: Uuid,
    part: Part,
    n: usize,
}

pub(in crate::canvas) struct Carry {
    was: Rc<Opened>,
    field: Field,
    to: Option<(Part, Option<usize>, usize)>,
}

fn position(part: Part, n: Option<usize>, end: usize, y: f32) -> (Part, Option<usize>, usize) {
    (part, n, n.map_or(end, |k| k + usize::from(y >= 16.0)))
}

#[derive(Default)]
pub(in crate::canvas) struct Geometry {
    pub(in crate::canvas) viewport: [f32; 4],
    owner: Option<(Uuid, Uuid, [usize; 4])>,
    offset: [f32; 2],
    boxes: Vec<(Part, Option<usize>, usize, [f32; 4])>,
}

impl Geometry {
    fn remember(
        &mut self,
        owner: (Uuid, Uuid, [usize; 4]),
        part: Part,
        n: Option<usize>,
        end: usize,
        rect: [f32; 4],
    ) {
        if self.owner.map(|(p, t, _)| (p, t)) != Some((owner.0, owner.1)) {
            self.boxes.clear();
        }
        self.owner = Some(owner);
        self.boxes
            .retain(|(part, n, _, _)| n.is_none_or(|n| n < owner.2[*part as usize]));
        if let Some(was) = self
            .boxes
            .iter_mut()
            .find(|(p, k, _, _)| (*p, *k) == (part, n))
        {
            *was = (part, n, end, rect);
        } else {
            self.boxes.push((part, n, end, rect));
        }
    }

    fn target(&self, [px, py]: [f32; 2]) -> Option<(Part, Option<usize>, usize)> {
        let [x, y, w, h] = self.viewport;
        if px < x || px >= x + w || py < y || py >= y + h {
            return None;
        }
        let found = self
            .boxes
            .iter()
            .filter(|(_, _, _, [x, y, w, h])| px >= *x && px < x + w && py >= *y && py < y + h)
            .max_by_key(|(_, n, _, _)| n.is_some());
        found.map(|(p, n, end, [_, y, _, _])| position(*p, *n, *end, py - y))
    }
}

fn column(p: &Pivot, part: Part, n: usize) -> Option<u32> {
    match part {
        Part::Rows => p.rows.get(n).map(|g| g.col),
        Part::Cols => p.cols.get(n).map(|g| g.col),
        Part::Values => p.values.get(n).map(|m| m.col),
        Part::Filter => p.filter.get(n).map(|(col, _)| *col),
    }
}

fn reorder<T>(list: &mut Vec<T>, n: usize, at: usize) {
    let field = list.remove(n);
    list.insert(at - usize::from(at > n), field);
}

pub(super) fn moves(mut menu: PopupMenu, from: Part) -> PopupMenu {
    for to in Part::ALL {
        if to != from
            && !matches!(
                (from, to),
                (Part::Rows, Part::Cols) | (Part::Cols, Part::Rows)
            )
        {
            menu = menu.item(PopupItem::new(
                format!("to:{}", to.key()),
                format!("Move to {}", to.title()),
            ));
        }
    }
    menu
}

pub(super) fn destination(id: &str) -> Option<Part> {
    let key = id.strip_prefix("to:")?;
    Part::ALL.into_iter().find(|part| part.key() == key)
}

impl Canvas {
    pub(in crate::canvas) fn field_scrolled(&mut self, pos: ScrollPos, tx: &mut Tx) {
        let by = pos.offset[1] - self.field_geometry.offset[1];
        self.field_geometry.offset = pos.offset;
        for (_, _, _, rect) in &mut self.field_geometry.boxes {
            rect[1] -= by;
        }
        if let Some(carry) = &mut self.field_drag {
            let next = tx
                .active_app_drag()
                .and_then(|drag| drag.pointer())
                .and_then(|point| self.field_geometry.target(point));
            if carry.to != next {
                carry.to = next;
                tx.instant();
                return;
            }
        }
        tx.live_only();
    }

    pub(super) fn move_field(
        &mut self,
        i: usize,
        from: Part,
        n: usize,
        to: Part,
        at: usize,
        tx: &mut Tx,
    ) {
        if self.busy() || self.pressing {
            return;
        }
        let p = self.project();
        let Some(mut next) = p.tables.get(i).and_then(|t| t.pivot.clone()) else {
            return;
        };
        let Some(col) = column(&next, from, n) else {
            return;
        };
        if at > to.len(&next) {
            return;
        }
        let calculated = next.calculated.contains_key(&col);
        if calculated && (from != Part::Values || to != Part::Values) {
            self.refuse("Calculated values stay in Values.", tx);
            return;
        }
        let Some(source) = p.group_source(i).filter(|s| col < s.t.cols || calculated) else {
            self.refuse("This source field is no longer available.", tx);
            return;
        };
        if from == to {
            match from {
                Part::Rows => reorder(&mut next.rows, n, at),
                Part::Cols => reorder(&mut next.cols, n, at),
                Part::Filter => reorder(&mut next.filter, n, at),
                Part::Values => {
                    let mut order: Vec<_> = (0..next.values.len()).collect();
                    reorder(&mut order, n, at);
                    reorder(&mut next.values, n, at);
                    next.remap_values(|n| order.iter().position(|old| *old == n));
                }
            }
        } else {
            let duplicate = match to {
                Part::Filter => next.filter.iter().any(|(c, _)| *c == col),
                Part::Rows | Part::Cols => {
                    let other = next
                        .rows
                        .iter()
                        .enumerate()
                        .any(|(k, g)| g.col == col && (from != Part::Rows || k != n))
                        || next
                            .cols
                            .iter()
                            .enumerate()
                            .any(|(k, g)| g.col == col && (from != Part::Cols || k != n));
                    other
                        && !source
                            .rows()
                            .any(|r| matches!(source.value(col, r), Value::Num(_)))
                }
                _ => false,
            };
            if duplicate {
                self.refuse("That field is already in this part of the pivot table.", tx);
                return;
            }
            let how = p.usual(i, col);
            let every = source.usual(col);
            let group = match from {
                Part::Rows => Some(next.rows.remove(n)),
                Part::Cols => Some(next.cols.remove(n)),
                Part::Values => {
                    next.change(from, n, "remove");
                    None
                }
                Part::Filter => {
                    next.filter.remove(n);
                    None
                }
            };
            match to {
                Part::Values => {
                    next.remap_values(|n| Some(n + usize::from(n >= at)));
                    next.values.insert(
                        at,
                        Measure {
                            col,
                            how,
                            show_as: ShowAs::Values,
                        },
                    );
                }
                Part::Filter => next
                    .filter
                    .insert(at, (col, Keep::Without(Default::default()))),
                _ => {
                    let group = group.unwrap_or(Group {
                        col,
                        every,
                        sort: Default::default(),
                        top: None,
                        subtotals: false,
                    });
                    match to {
                        Part::Rows => next.rows.insert(at, group),
                        _ => next.cols.insert(at, group),
                    }
                }
            }
        }
        if next.same_definition(p.tables[i].pivot.as_ref().unwrap()) {
            return;
        }
        let name = next
            .calculated
            .get(&col)
            .map_or_else(|| source.field_name(col), |c| c.name.clone());
        self.change_pivot(
            i,
            move |pivot| {
                (pivot.rows, pivot.cols, pivot.values, pivot.filter) =
                    (next.rows, next.cols, next.values, next.filter);
                pivot.calculated = next.calculated;
            },
            tx,
        );
        tx.announce(
            format!("{name} moved to {}.", to.title()),
            LiveRegion::Polite,
        );
    }

    fn end_field_drag(&mut self, tx: &mut Tx) {
        if let Some(carry) = self.field_drag.take() {
            if carry.was.at(self.project()).is_none() {
                self.refuse(STALE, tx);
            }
            tx.instant();
        }
    }
}

pub(super) fn source(s: &Canvas, was: Rc<Opened>, part: Part, n: usize, node: El) -> El {
    let field = Field {
        project: s.project().id,
        table: was.table,
        part,
        n,
    };
    let check = was.clone();
    node.cursor(Cursor::Grab)
        .draggable(move |s: &Canvas| {
            let i = check.at(s.project())?;
            let col = column(&check.pivot, part, n)?;
            (!s.busy()
                && !s.pressing
                && !s.is_typing()
                && s.ranging.is_none()
                && s.project().chosen_pivot() == Some(i)
                && (col < s.project().group_source(i)?.t.cols
                    || check.pivot.calculated.contains_key(&col)))
            .then(|| DragPayload::new(field))
        })
        .on_payload_drag_start(move |s: &mut Canvas, _, tx| {
            s.field_drag = Some(Carry {
                was: was.clone(),
                field,
                to: None,
            });
            tx.instant();
        })
        .on_payload_drag_end(|s: &mut Canvas, _, tx| s.end_field_drag(tx))
}

pub(super) fn target(
    s: &Canvas,
    i: usize,
    part: Part,
    n: Option<usize>,
    end: usize,
    node: El,
    t: &Theme,
) -> El {
    let p = s.project();
    let owner = (
        p.id,
        p.tables[i].id,
        Part::ALL.map(|part| part.len(p.tables[i].pivot.as_ref().unwrap())),
    );
    let key = n.map_or_else(
        || format!("pivot-part-{}", part.key()),
        |n| format!("pivot-slot-{}-{n}", part.key()),
    );
    let mut wrapper = col().key(key).w_full();
    if let Some(n) = n {
        wrapper = wrapper.py(3.0);
        for (at, y) in [(n, 0.0), (n + 1, 32.0)] {
            if s.field_drag
                .as_ref()
                .and_then(|d| d.to)
                .is_some_and(|(p, _, k)| (p, k) == (part, at))
            {
                wrapper = wrapper.child(
                    el().key(format!("pivot-drop-line-{}-{at}", part.key()))
                        .absolute(0.0, y)
                        .w_full()
                        .h(2.0)
                        .fill(t.accent)
                        .inert(),
                );
            }
        }
    } else if end == 0
        && s.field_drag
            .as_ref()
            .and_then(|d| d.to)
            .is_some_and(|(p, _, _)| p == part)
    {
        wrapper = wrapper.child(
            el().key(format!("pivot-drop-line-{}-0", part.key()))
                .absolute(0.0, 30.0)
                .w_full()
                .h(2.0)
                .fill(t.accent)
                .inert(),
        );
    }
    wrapper
        .child(node.key("pivot-field-content"))
        .on_layout_tx(move |s: &mut Canvas, rect, tx| {
            if s.field_drag.is_none() {
                s.field_geometry.remember(owner, part, n, end, rect);
            }
            tx.live_only();
        })
        .accepts_payload(move |s: &Canvas, payload| {
            payload.downcast_ref::<Field>().is_some_and(|field| {
                s.field_drag.is_some()
                    && field.project == s.project().id
                    && s.project()
                        .tables
                        .get(i)
                        .is_some_and(|t| t.id == field.table)
            })
        })
        .on_payload_hover(move |s: &mut Canvas, hover, tx| {
            if let Some(carry) = &mut s.field_drag {
                let before = carry.to;
                if hover.left() {
                    if carry
                        .to
                        .is_some_and(|(p, owner, _)| (p, owner) == (part, n))
                    {
                        carry.to = None;
                    }
                } else if let Some(point) = hover.point() {
                    carry.to = Some(position(part, n, end, point.y));
                }
                if before != carry.to {
                    tx.instant();
                } else {
                    tx.live_only();
                }
            }
        })
        .on_payload_drop_as(move |s: &mut Canvas, field: &Field, point, tx| {
            let Some(carry) = s.field_drag.take() else {
                return;
            };
            tx.instant();
            if (
                carry.field.project,
                carry.field.table,
                carry.field.part,
                carry.field.n,
            ) != (field.project, field.table, field.part, field.n)
            {
                return;
            }
            if let Some(i) = s.still(&carry.was, tx) {
                s.move_field(
                    i,
                    field.part,
                    field.n,
                    part,
                    position(part, n, end, point.y).2,
                    tx,
                );
            }
        })
}
