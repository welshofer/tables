use super::*;
use crate::theme::{Theme, font};
use crate::ui;
use rune::{El, PageOrientation, PaperSize, col, row, text};
use uuid::Uuid;

pub(in crate::canvas) struct Panel {
    canvas: Uuid,
    printing: bool,
    options: PrintOptions,
    fit: bool,
}

impl Canvas {
    fn print_ready(&mut self, tx: &mut Tx) -> bool {
        let ready = self.chart_data.is_none();
        if !ready {
            self.refuse(
                "Choose Done or Cancel for the chart’s data before printing or exporting.",
                tx,
            );
        }
        ready
    }

    pub(in crate::canvas) fn show_print(&mut self, printing: bool, tx: &mut Tx) {
        if !self.print_ready(tx) {
            return;
        }
        self.printing = Some(Panel {
            canvas: self.project().id,
            printing,
            fit: true,
            options: PrintOptions::new()
                .job_name(&self.project().name)
                .margins(PrintMargins::none()),
        });
        tx.focus("pdf-letter", true);
        tx.instant();
    }

    fn finish_print(&mut self, tx: &mut Tx) {
        let Some(panel) = self.printing.take() else {
            return;
        };
        tx.blur();
        if panel.canvas != self.project().id {
            return self.refuse(
                "The canvas changed. Choose Print or Export as PDF again.",
                tx,
            );
        }
        if !self.print_ready(tx) {
            return;
        }
        self.print_with(panel.options, panel.fit, panel.printing, tx);
    }
}

fn close(s: &mut Canvas, tx: &mut Tx) {
    s.printing = None;
    tx.blur();
    tx.instant();
}

pub(in crate::canvas) fn view(s: &Canvas, t: &Theme, width: f32) -> Option<El> {
    let p = s.printing.as_ref()?;
    let mut body = col().gap(12.0).child(
        text(if p.printing { "Print" } else { "Export as PDF" })
            .font(font(15.0, 600.0))
            .color(t.text),
    );
    for (title, choices) in [
        (
            "Paper",
            vec![
                (
                    "pdf-letter",
                    "Letter",
                    p.options.paper_size == PaperSize::Letter,
                ),
                ("pdf-a4", "A4", p.options.paper_size == PaperSize::A4),
            ],
        ),
        (
            "Orientation",
            vec![
                (
                    "pdf-portrait",
                    "Portrait",
                    p.options.orientation == PageOrientation::Portrait,
                ),
                (
                    "pdf-landscape",
                    "Landscape",
                    p.options.orientation == PageOrientation::Landscape,
                ),
            ],
        ),
        (
            "Scale",
            vec![
                ("pdf-fit", "Fit to One Page Wide", p.fit),
                ("pdf-actual", "100%", !p.fit),
            ],
        ),
    ] {
        let mut group = row()
            .gap(8.0)
            .child(text(title).font(font(13.0, 400.0)).color(t.text).w(80.0));
        for (key, label, on) in choices {
            group = group.child(
                ui::button(t, key, label)
                    .tab_always(true)
                    .press_on_return()
                    .role("radio")
                    .checked(on)
                    .px(8.0)
                    .fill(if on { t.accent.alpha(0.15) } else { t.hover })
                    .child(text(label).font(font(12.0, 400.0)).color(t.text))
                    .on_press(move |s: &mut Canvas| {
                        let Some(p) = &mut s.printing else { return };
                        match key {
                            "pdf-letter" => p.options.paper_size = PaperSize::Letter,
                            "pdf-a4" => p.options.paper_size = PaperSize::A4,
                            "pdf-portrait" => p.options.orientation = PageOrientation::Portrait,
                            "pdf-landscape" => p.options.orientation = PageOrientation::Landscape,
                            "pdf-fit" => p.fit = true,
                            _ => p.fit = false,
                        }
                    }),
            );
        }
        body = body.child(group);
    }
    let name = if p.printing { "Print…" } else { "Export…" };
    body = body.child(
        row()
            .w_full()
            .gap(8.0)
            .child(rune::el().grow(1.0))
            .child(
                ui::button(t, "pdf-cancel", "Cancel")
                    .tab_always(true)
                    .press_on_return()
                    .px(10.0)
                    .child(text("Cancel").font(font(13.0, 400.0)).color(t.text))
                    .on_press(close),
            )
            .child(
                ui::button(t, "pdf-go", name)
                    .tab_always(true)
                    .press_on_return()
                    .px(10.0)
                    .child(text(name).font(font(13.0, 600.0)).color(t.text))
                    .on_press(Canvas::finish_print),
            ),
    );
    Some(
        ui::panel(t)
            .key("print-options")
            .role("dialog")
            .label("Print and PDF Options")
            .anchored("toolbar", rune::Side::Bottom, rune::Align::Center, 6.0)
            .w(460.0_f32.min(width - 24.0))
            .padding(16.0)
            .modal_tx(true, close)
            .child(body),
    )
}
