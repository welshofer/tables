//! Draws an image on the canvas, or says that its file is missing.

use super::store::Shown;
use crate::canvas::charts::{Grips, handles};
use crate::canvas::layers::Layer;
use crate::canvas::{Canvas, spoken::At};
use crate::theme::{Theme, font};
use rune::{Align, Cursor, El, Icon, Tx, col, el, icon, text};

static MISSING: Icon = Icon::svg(
    "missing-image",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M8 4.5h10a3 3 0 0 1 3 3v9M18.5 19.5H6a3 3 0 0 1-3-3v-9c0-.7.25-1.4.65-1.9M3.2 16l4.6-4.2 3 2.6"/><path d="M3 3l18 18"/></svg>"#,
);

pub(in crate::canvas) fn view(s: &Canvas, t: &Theme, i: usize) -> El {
    let p = s.project();
    let chart = &p.charts[i];
    let (project, id) = (p.id, chart.id);
    let ([w, h], [x, y]) = (chart.size, chart.position.get());
    let [px, py] = p.pan.get();
    let selected = p.chart == Some(i) || p.mixed.contains(&Layer::Chart(id));
    let image = chart.image.as_ref();
    let shown = image
        .filter(|_| s.images.near([x + px, y + py], chart.size))
        .map(|image| s.images.show(image, s.images.pixels(w.max(h) * p.zoom)));
    let missing = matches!(shown, Some(Shown::Missing));
    let name = chart.spoken_image().unwrap_or("Image");
    let picture = match &shown {
        Some(Shown::Here(pixels)) => {
            let opacity = image.map_or(100, |image| image.opacity);
            let picture = el().pixels(pixels).opacity(f32::from(opacity) / 100.0);
            picture.absolute(0.0, 0.0).size(w, h)
        }
        Some(Shown::Missing) => gone(t, chart.size),
        _ => el().absolute(0.0, 0.0).size(w, h).fill(t.field),
    };
    let card = el()
        .key(format!("chart-{i}"))
        .role("image")
        .label(match missing {
            true => format!("{name}, missing image"),
            false => name.to_owned(),
        })
        .absolute(0.0, 0.0)
        .live_offset(&chart.position)
        .size(w, h)
        .cursor(Cursor::Grab)
        .on_secondary_press(move |s: &mut Canvas, at, tx| s.chart_menu(project, id, at, tx))
        .on_drag(move |s: &mut Canvas, d, tx| s.drag_chart(i, None, d, tx))
        .child(
            picture
                .key(format!("chart-{i}-picture"))
                .inert()
                .a11y_hidden(),
        )
        .children(selected.then(|| {
            let ring = el().absolute(0.0, 0.0).size(w, h);
            ring.border(1.5, t.accent).inert().a11y_hidden()
        }));
    let card = s.reachable(card, At::Chart(i)).a11y_action(
        "menu",
        "Menu for Image",
        move |s: &mut Canvas, tx: &mut Tx| s.object_menu(project, id, true, tx),
    );
    handles(card, t, i, chart.size, selected, Grips::Image, chart.locked)
}

/// Where an image was whose file is gone.
fn gone(t: &Theme, [w, h]: [f32; 2]) -> El {
    let glyph = icon(&MISSING, (w.min(h) * 0.5).clamp(6.0, 26.0)).color(t.muted);
    let words = text("This image is missing.")
        .font(font(13.0, 450.0))
        .color(t.muted)
        .align(Align::Center);
    col()
        .absolute(0.0, 0.0)
        .size(w, h)
        .center()
        .gap(8.0)
        .radius(5.0_f32.min(w.min(h) / 4.0))
        .fill(t.field)
        .border(1.0, t.edge)
        .child(glyph)
        .children((w >= 170.0 && h >= 72.0).then_some(words))
}
