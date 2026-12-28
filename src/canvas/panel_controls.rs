use crate::{
    theme::{Theme, font},
    ui,
};
use rune::{Color, El, text};

pub(super) fn button(t: &Theme, key: &str, label: &str, primary: bool) -> El {
    let b = ui::button(t, key, label)
        .tab_always(true)
        .press_on_return()
        .min_w(72.0)
        .px(10.0)
        .fill(if primary { t.accent } else { t.field })
        .child(
            text(label.to_owned())
                .font(font(13.0, 550.0))
                .color(if primary { t.on_accent } else { t.text }),
        );
    if primary { b.default_button() } else { b }
}

pub(super) fn segments(t: &Theme, label: &str) -> El {
    ui::tool_group(t)
        .role("radiogroup")
        .label(label.to_owned())
        .w_full()
        .h(30.0)
        .padding(2.0)
        .radius(7.0)
}

pub(super) fn segment(t: &Theme, key: &str, label: &str, on: bool) -> El {
    ui::button(t, key, label)
        .role("radio")
        .checked(on)
        .tab_always(true)
        .press_on_return()
        .grow(1.0)
        .h(26.0)
        .radius(5.0)
        .fill(if on { t.bg } else { Color::TRANSPARENT })
        .child(
            text(label.to_owned())
                .font(font(12.0, if on { 600.0 } else { 500.0 }))
                .color(if on { t.text } else { t.muted }),
        )
}
