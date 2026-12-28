//! Numeral-system choices use the same formatting and undo path as other numbers.

use super::Canvas;
use crate::engine::{Format, numeral::Numeral};
use crate::theme::{Theme, font, icons};
use rune::{Cursor, El, PopupItem, PopupMenu, Tx, col, icon, row, text};

pub(super) fn panel(format: Format, t: &Theme) -> Option<El> {
    let now = Numeral::of(format)?;
    let places = if now.places == 0 {
        "Automatic".into()
    } else {
        now.places.to_string()
    };
    let negative = if now.complement {
        "Two’s Complement"
    } else {
        "Minus Sign"
    };
    let button = |key: &'static str, label: String, field: &'static str| {
        row()
            .key(key)
            .role("button")
            .focusable(true)
            .label(label.clone())
            .w_full()
            .h(30.0)
            .px(10.0)
            .items_center()
            .radius(6.0)
            .fill(t.field)
            .hover(t.hover)
            .press(t.press)
            .cursor(Cursor::Pointer)
            .child(
                text(label)
                    .font(font(12.0, 500.0))
                    .color(t.text)
                    .truncate()
                    .grow(1.0),
            )
            .child(icon(&icons::CHEVRON, 14.0).color(t.muted))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                s.finish(true, tx);
                let p = s.project();
                let target = (p.id, p.tables[p.active.0].id, p.range());
                let mut menu = PopupMenu::new();
                match field {
                    "base" => {
                        for base in 2..=36 {
                            menu = menu.item(
                                PopupItem::new(
                                    format!("radix:base:{base}"),
                                    format!("Base {base}"),
                                )
                                .checked(now.base == base),
                            );
                        }
                    }
                    "places" => {
                        for places in 0..=64 {
                            let label = if places == 0 {
                                "Automatic".into()
                            } else {
                                places.to_string()
                            };
                            menu = menu.item(
                                PopupItem::new(format!("radix:places:{places}"), label)
                                    .checked(now.places == places),
                            );
                        }
                    }
                    _ => {
                        menu = menu
                            .item(
                                PopupItem::new("radix:negative:minus", "Minus Sign")
                                    .checked(!now.complement),
                            )
                            .item(
                                PopupItem::new("radix:negative:twos", "Two’s Complement")
                                    .checked(now.complement)
                                    .enabled([2, 8, 16].contains(&now.base)),
                            );
                    }
                }
                tx.popup_menu(menu, key, move |s: &mut Canvas, id, tx| {
                    if let Some(id) = id {
                        let p = s.project();
                        if target != (p.id, p.tables[p.active.0].id, p.range()) {
                            s.notice =
                                Some("The selection changed. Choose the number system again.");
                            tx.announce(s.notice.unwrap(), rune::LiveRegion::Assertive);
                            return;
                        }
                        s.act(id, tx);
                    }
                });
            })
    };
    Some(col().w_full().gap(8.0)
        .child(button("numeral-base", format!("Base: {}", now.base), "base"))
        .child(button("numeral-places", format!("Minimum Places: {places}"), "places"))
        .child(button("numeral-negative", format!("Negative Numbers: {negative}"), "negative"))
        .child(        text("Numbers are rounded only for display; their values are kept. Very large values show ###. This format stays on this Mac when syncing with Google Sheets.")
            .w_full().font(font(11.0, 400.0)).color(t.muted)))
}

impl Canvas {
    pub(super) fn numeral(&mut self, id: &str, tx: &mut Tx) {
        let result = (|| {
            let mut next = if id == "numerals" {
                Numeral::default()
            } else {
                let p = self.project();
                Numeral::of(p.results.format(p.active.0, p.active.1))
                    .ok_or("The number format changed. Choose Numeral System again.")?
            };
            if id != "numerals" {
                let (field, value) = id
                    .strip_prefix("radix:")
                    .and_then(|s| s.split_once(':'))
                    .ok_or("Choose a listed number system option.")?;
                match field {
                    "base" => {
                        next.base = value.parse().map_err(|_| "Choose a base from 2 to 36.")?;
                        if ![2, 8, 16].contains(&next.base) {
                            next.complement = false;
                        }
                    }
                    "places" => {
                        next.places = value.parse().map_err(|_| "Choose up to 64 places.")?
                    }
                    "negative" => {
                        next.complement = match value {
                            "minus" => false,
                            "twos" => true,
                            _ => return Err("Choose a listed negative number style."),
                        }
                    }
                    _ => return Err("Choose a listed number system option."),
                }
            }
            Numeral::new(next.base, next.places, next.complement)
        })();
        match result {
            Ok(next) => self.restyle(
                |style| {
                    style.format = next.format();
                    style.decimals = None;
                },
                tx,
            ),
            Err(message) => {
                self.notice = Some(message);
                tx.announce(message, rune::LiveRegion::Assertive);
            }
        }
    }
}
