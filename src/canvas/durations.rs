use super::Canvas;
use crate::engine::{Format, pattern::Pattern};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{El, LiveRegion, PopupItem, PopupMenu, Tx, col, icon, text};

const UNITS: [&str; 3] = ["Hours", "Minutes", "Seconds"];
const PAIRS: [(usize, usize); 6] = [(0, 0), (0, 1), (0, 2), (1, 1), (1, 2), (2, 2)];
const PATTERNS: [[&str; 6]; 2] = [
    ["[h]", "[h]:mm", "[h]:mm:ss", "[m]", "[m]:ss", "[s]"],
    [
        "[h]\"h\"",
        "[h]\"h \"m\"m\"",
        "[h]\"h \"m\"m \"s\"s\"",
        "[m]\"m\"",
        "[m]\"m \"s\"s\"",
        "[s]\"s\"",
    ],
];

#[derive(Clone, Copy)]
pub(super) struct Settings {
    from: usize,
    to: usize,
    units: bool,
}

pub(super) fn of(f: Format) -> Option<Settings> {
    let Format::Custom(p) = f else { return None };
    for (units, patterns) in PATTERNS.iter().enumerate() {
        if let Some(i) = patterns.iter().position(|pat| *pat == p.text()) {
            let (from, to) = PAIRS[i];
            return Some(Settings {
                from,
                to,
                units: units == 1,
            });
        }
    }
    None
}

impl Settings {
    fn format(self) -> Format {
        let i = PAIRS
            .iter()
            .position(|p| *p == (self.from, self.to))
            .unwrap();
        Format::Custom(Pattern::new(PATTERNS[usize::from(self.units)][i]))
    }
}

pub(super) fn panel(f: Format, t: &Theme) -> Option<El> {
    let now = of(f)?;
    let style = if now.units { "Units" } else { "Time" };
    let button = |key: &'static str, field: &'static str, label: String| {
        ui::button(t, key, &label)
            .w_full()
            .tab_always(true)
            .child(text(label).font(font(12.0, 500.0)).color(t.text).grow(1.0))
            .child(icon(&icons::CHEVRON, 14.0).color(t.muted))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                if !s.finish_command(tx) {
                    return;
                }
                let p = s.project();
                let target = (p.id, p.tables[p.active.0].id, p.range());
                let mut menu = PopupMenu::new();
                if field == "style" {
                    menu = menu
                        .item(
                            PopupItem::new("pattern:[h]:mm:ss", "1:05:00")
                                .checked(!now.units && now.from == 0 && now.to == 2),
                        )
                        .item(
                            PopupItem::new("duration:units", "1h 5m")
                                .checked(now.units && !(now.from == 1 && now.to == 1)),
                        )
                        .item(
                            PopupItem::new("duration:minutes", "65m")
                                .checked(now.units && now.from == 1 && now.to == 1),
                        )
                        .separator()
                        .item(
                            PopupItem::new("pattern:[h]:mm", "1:05")
                                .checked(!now.units && now.from == 0 && now.to == 1),
                        );
                } else {
                    for (i, unit) in UNITS.iter().enumerate() {
                        menu = menu.item(
                            PopupItem::new(format!("duration:{field}:{i}"), *unit)
                                .checked(i == if field == "from" { now.from } else { now.to }),
                        );
                    }
                }
                tx.popup_menu(menu, key, move |s: &mut Canvas, id, tx| {
                    let Some(id) = id else { return };
                    let p = s.project();
                    if target != (p.id, p.tables[p.active.0].id, p.range()) {
                        s.notice = Some("The selection changed. Choose the duration again.");
                        tx.announce(s.notice.unwrap(), LiveRegion::Assertive);
                        return;
                    }
                    s.act(id, tx);
                });
            })
    };
    Some(
        col()
            .w_full()
            .gap(8.0)
            .child(button(
                "format-style",
                "style",
                format!("Duration Style: {style}"),
            ))
            .child(button(
                "duration-from",
                "from",
                format!("Largest Unit: {}", UNITS[now.from]),
            ))
            .child(button(
                "duration-to",
                "to",
                format!("Smallest Unit: {}", UNITS[now.to]),
            )),
    )
}

impl Canvas {
    pub(super) fn duration(&mut self, id: &str, tx: &mut Tx) {
        if !self.finish_command(tx) {
            return;
        }
        let result = (|| {
            let mut next = if id == "duration" {
                Settings {
                    from: 0,
                    to: 1,
                    units: false,
                }
            } else {
                let p = self.project();
                of(p.results.format(p.active.0, p.active.1))
                    .ok_or("The format changed. Choose Duration again.")?
            };
            match id {
                "duration" => {}
                "duration:units" => {
                    next = Settings {
                        from: 0,
                        to: 1,
                        units: true,
                    }
                }
                "duration:minutes" => {
                    next = Settings {
                        from: 1,
                        to: 1,
                        units: true,
                    }
                }
                _ => {
                    let (field, unit) = id
                        .strip_prefix("duration:")
                        .and_then(|s| s.split_once(':'))
                        .ok_or("Choose a listed duration option.")?;
                    let unit: usize = unit
                        .parse()
                        .map_err(|_| "Choose Hours, Minutes or Seconds.")?;
                    if unit > 2 {
                        return Err("Choose Hours, Minutes or Seconds.");
                    }
                    match field {
                        "from" => {
                            next.from = unit;
                            next.to = next.to.max(unit);
                        }
                        "to" => {
                            next.to = unit;
                            next.from = next.from.min(unit);
                        }
                        _ => return Err("Choose a listed duration option."),
                    }
                }
            }
            Ok(next.format())
        })();
        match result {
            Ok(f) => {
                self.restyle(
                    |style| {
                        style.format = f;
                        style.decimals = None;
                        style.control = None;
                    },
                    tx,
                );
                self.inspector = true;
                self.organizing = false;
            }
            Err(message) => {
                self.notice = Some(message);
                tx.announce(message, LiveRegion::Assertive);
            }
        }
    }
}
