use super::{Canvas, INITIAL_COLS, INITIAL_ROWS, Table, panel_controls};
use crate::engine::Sheet;
use crate::theme::{Theme, font};
use crate::ui;
use rune::{ColorScheme, El, Key, TextEdit, Tx, col, row, text, text_input};
use rune_kit::Checkbox;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
enum Currency {
    #[default]
    Dollar,
    Euro,
    Pound,
    Yen,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Values {
    pub(super) cols: u32,
    pub(super) rows: u32,
    pub(super) header: bool,
    pub(super) complete: bool,
    appearance: Appearance,
    currency: Currency,
}

impl Default for Values {
    fn default() -> Self {
        Self {
            cols: INITIAL_COLS,
            rows: INITIAL_ROWS,
            header: true,
            complete: true,
            appearance: Appearance::System,
            currency: Currency::Dollar,
        }
    }
}

impl Values {
    pub(super) fn scheme(&self) -> ColorScheme {
        match self.appearance {
            Appearance::System => ColorScheme::System,
            Appearance::Light => ColorScheme::Light,
            Appearance::Dark => ColorScheme::Dark,
        }
    }

    pub(super) fn dark(&self, system: bool) -> bool {
        match self.appearance {
            Appearance::System => system,
            Appearance::Light => false,
            Appearance::Dark => true,
        }
    }

    pub(super) fn currency_command(&self) -> String {
        match self.currency {
            Currency::Dollar => "currency".into(),
            Currency::Euro => "pattern:\"€\"#,##0.00".into(),
            Currency::Pound => "pattern:\"£\"#,##0.00".into(),
            Currency::Yen => "pattern:\"¥\"#,##0".into(),
        }
    }

    pub(super) fn blank(&self, name: &str) -> Table {
        let mut t = Table::new(name, Sheet::default());
        (t.cols, t.rows, t.sheet.header) = (self.cols, self.rows, self.header);
        t
    }
}

pub(super) struct State {
    pub(super) values: Values,
    pub(super) panel: Option<Panel>,
    store: rune::prefs::Prefs,
}

impl Default for State {
    fn default() -> Self {
        Self::load(rune::prefs::Prefs::memory(), true)
    }
}

impl State {
    pub(super) fn load(store: rune::prefs::Prefs, inherited_completion: bool) -> Self {
        let values = store
            .get::<String>("settings")
            .and_then(|s| serde_json::from_str::<Values>(&s).ok())
            .filter(|v| (1..=100).contains(&v.cols) && (1..=2000).contains(&v.rows))
            .unwrap_or_else(|| Values {
                complete: inherited_completion,
                ..Values::default()
            });
        Self {
            values,
            panel: None,
            store,
        }
    }

    pub(super) fn remember_completion(&mut self, complete: bool) -> Result<(), &'static str> {
        self.values.complete = complete;
        self.persist()
    }

    /// What the assistant keeps: which service and model it uses, never a key.
    #[cfg(target_os = "macos")]
    pub(super) fn assistant<T: serde::de::DeserializeOwned + Default>(&self) -> T {
        let kept = self.store.get::<String>("assistant");
        kept.and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    #[cfg(target_os = "macos")]
    pub(super) fn remember_assistant(&mut self, kept: &impl Serialize) -> Result<(), &'static str> {
        let text = serde_json::to_string(kept).map_err(|_| "Couldn’t prepare Settings.")?;
        self.store
            .set("assistant", &text)
            .map_err(|_| "Couldn’t save Settings. Check available space.")
    }

    fn persist(&mut self) -> Result<(), &'static str> {
        let value =
            serde_json::to_string(&self.values).map_err(|_| "Couldn’t prepare Settings.")?;
        self.store
            .set("settings", &value)
            .map_err(|_| "Couldn’t save Settings. Check available space.")
    }
}

pub(super) struct Panel {
    values: Values,
    cols: TextEdit,
    rows: TextEdit,
    focus: Option<(String, bool)>,
}

impl Canvas {
    pub(super) fn show_settings(&mut self, tx: &mut Tx) {
        let v = self.settings.values.clone();
        let focus = self.quick_focus.take().or_else(|| {
            tx.focused()
                .map(str::to_owned)
                .or_else(|| self.editing.map(|p| p.key().to_owned()))
                .map(|f| (f, tx.focus_visible()))
        });
        self.settings.panel = Some(Panel {
            cols: TextEdit::new(v.cols.to_string()),
            rows: TextEdit::new(v.rows.to_string()),
            values: v,
            focus,
        });
        tx.focus("settings-system", true);
        tx.instant();
    }

    fn save_settings(&mut self, tx: &mut Tx) {
        let Some(p) = &self.settings.panel else {
            return;
        };
        let cols = p
            .cols
            .text
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=100).contains(n));
        let rows = p
            .rows
            .text
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=2000).contains(n));
        let (Some(cols), Some(rows)) = (cols, rows) else {
            return self.refuse("New tables need 1–100 columns and 1–2,000 rows.", tx);
        };
        let before = self.settings.values.clone();
        self.settings.values = Values {
            cols,
            rows,
            ..p.values.clone()
        };
        if let Err(why) = self.settings.persist() {
            self.settings.values = before;
            return self.refuse(why, tx);
        }
        self.autocompleting = self.settings.values.complete;
        if let Some(handle) = &self.menus.handle {
            handle.set_color_scheme(self.settings.values.scheme());
        } else {
            tx.set_color_scheme(self.settings.values.scheme());
        }
        self.changed();
        close(self, tx);
    }
}

fn close(s: &mut Canvas, tx: &mut Tx) {
    s.notice = None;
    let focus = s.settings.panel.take().and_then(|p| p.focus);
    if let Some((key, ring)) = focus {
        tx.focus(key, ring);
    } else {
        tx.blur();
    }
    tx.instant();
}

pub(super) fn view(s: &Canvas, t: &Theme, width: f32, height: f32) -> Option<El> {
    let p = s.settings.panel.as_ref()?;
    let appearance = p.values.appearance;
    let currency = p.values.currency;
    let label = |name: &str| {
        row()
            .w(92.0)
            .h(30.0)
            .items_center()
            .justify_end()
            .child(text(name.to_owned()).font(font(12.0, 400.0)).color(t.text))
    };
    let mut body = col()
        .w_full()
        .gap(10.0)
        .child(text("Settings").font(font(15.0, 600.0)).color(t.text));
    for (name, choices) in [
        (
            "Appearance",
            vec![
                (
                    "settings-system",
                    "Automatic",
                    appearance == Appearance::System,
                ),
                ("settings-light", "Light", appearance == Appearance::Light),
                ("settings-dark", "Dark", appearance == Appearance::Dark),
            ],
        ),
        (
            "Currency",
            vec![
                ("settings-dollar", "Dollar", currency == Currency::Dollar),
                ("settings-euro", "Euro", currency == Currency::Euro),
                ("settings-pound", "Pound", currency == Currency::Pound),
                ("settings-yen", "Yen", currency == Currency::Yen),
            ],
        ),
    ] {
        let mut group = panel_controls::segments(t, name);
        for (key, label, on) in choices {
            group = group.child(panel_controls::segment(t, key, label, on).on_press(
                move |s: &mut Canvas| {
                    let Some(p) = &mut s.settings.panel else {
                        return;
                    };
                    match key {
                        "settings-system" => p.values.appearance = Appearance::System,
                        "settings-light" => p.values.appearance = Appearance::Light,
                        "settings-dark" => p.values.appearance = Appearance::Dark,
                        "settings-dollar" => p.values.currency = Currency::Dollar,
                        "settings-euro" => p.values.currency = Currency::Euro,
                        "settings-pound" => p.values.currency = Currency::Pound,
                        _ => p.values.currency = Currency::Yen,
                    }
                },
            ));
        }
        body = body.child(
            row()
                .items_center()
                .gap(12.0)
                .child(label(name))
                .child(group.grow(1.0)),
        );
    }
    let input = |key: &'static str, label: &'static str, value: &TextEdit, cols: bool| {
        text_input(value, font(12.0, 400.0))
            .key(key)
            .label(label)
            .single_line()
            .size(64.0, 28.0)
            .px(6.0)
            .radius(7.0)
            .align_y(rune::Align::Center)
            .fill(t.field)
            .color(t.text)
            .on_edit_opt(move |s: &mut Canvas| {
                let p = s.settings.panel.as_mut()?;
                Some(if cols { &mut p.cols } else { &mut p.rows })
            })
            .on_input_key(|s: &mut Canvas, ev, tx| {
                if ev.key != Key::Enter {
                    return false;
                }
                s.save_settings(tx);
                true
            })
    };
    body = body.child(
        row()
            .gap(8.0)
            .items_center()
            .child(label("New Tables").mr(4.0))
            .child(text("Columns").font(font(12.0, 400.0)).color(t.text))
            .child(input("settings-cols", "New Table Columns", &p.cols, true))
            .child(text("Rows").font(font(12.0, 400.0)).color(t.text))
            .child(input("settings-rows", "New Table Rows", &p.rows, false)),
    );
    for (key, label, on) in [
        (
            "settings-header",
            "Header Row in New Tables",
            p.values.header,
        ),
        (
            "settings-complete",
            "Complete While Typing",
            p.values.complete,
        ),
    ] {
        body = body.child(
            Checkbox::new(on)
                .label(label)
                .on_toggle(move |s: &mut Canvas| {
                    let Some(p) = &mut s.settings.panel else {
                        return;
                    };
                    if key == "settings-header" {
                        p.values.header = !p.values.header;
                    } else {
                        p.values.complete = !p.values.complete;
                    }
                })
                .build(&ui::kit(t))
                .key(key)
                .ml(104.0)
                .tab_always(true)
                .press_on_return(),
        );
    }
    body = body.child(
        row()
            .w_full()
            .gap(8.0)
            .child(rune::el().grow(1.0))
            .child(
                ui::button(t, "settings-cancel", "Cancel")
                    .tab_always(true)
                    .no_press_on_return()
                    .px(10.0)
                    .min_w(72.0)
                    .fill(t.field)
                    .child(text("Cancel").font(font(13.0, 400.0)).color(t.text))
                    .on_press(close),
            )
            .child(
                ui::button(t, "settings-save", "Done")
                    .tab_always(true)
                    .press_on_return()
                    .px(10.0)
                    .min_w(72.0)
                    .default_button()
                    .fill(t.accent)
                    .child(text("Done").font(font(13.0, 600.0)).color(t.on_accent))
                    .on_press(Canvas::save_settings),
            ),
    );
    Some(
        rune::el()
            .absolute(0.0, 0.0)
            .size(width, height)
            .center()
            .child(
                ui::panel(t)
                    .key("settings-panel")
                    .role("dialog")
                    .label("Settings")
                    .w(490.0_f32.min(width - 24.0))
                    .padding(16.0)
                    .modal_tx(true, close)
                    .child(body),
            ),
    )
}
