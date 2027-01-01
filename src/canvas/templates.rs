//! Canvases to start from: tables with example entries and working totals, and a chart of them.

mod own;
mod review;
pub(super) use own::Shelf;

use super::charts::{Chart, ChartKind};
use super::layout::{EDGE, GAP};
use super::rules::{Rule, Test};
use super::table_styles::Design;
use super::{Canvas, Project, Table, names};
use crate::engine::{Format, HAlign, NumericControl, NumericKind, Pos, Rect, Sheet, Style, Tint};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{
    Color, El, Key, KeyEvent, LiveRegion, Path, Shape, Tx, canvas, col, el, icon, row, text,
};
use std::f32::consts::{FRAC_PI_2, TAU};

struct Template {
    name: &'static str,
    about: &'static str,
    parts: &'static [Part],
    /// Shows the last table: what kind, its title, its last column and the one of a donut.
    chart: Option<(ChartKind, &'static str, u32, Option<u32>)>,
}

struct Part {
    name: &'static str,
    design: Design,
    footer: bool,
    /// Rows of cells with a tab between them. The first has the headings.
    rows: &'static str,
    looks: &'static [(Look, [u32; 4])],
}

/// How cells look from the first to the last of two columns and two rows.
enum Look {
    Money,
    Percent,
    Checkbox,
    Slider([f64; 3]),
    Centered,
    Wide,
    /// Red if less than nothing.
    Loss,
    /// Orange if more than nothing.
    Need,
}

const END: u32 = u32::MAX;
const BELOW: [u32; 2] = [1, END];

const fn cols(first: u32, last: u32) -> [u32; 4] {
    [first, last, BELOW[0], BELOW[1]]
}

const ALL: [Template; 8] = [
    Template {
        name: "Budget",
        about: "Compare planned and actual spending",
        parts: &[Part {
            name: "Budget",
            design: Design::Green,
            footer: true,
            rows: "Category\tPlanned\tActual\tLeft\n\
                Rent\t1200\t1200\t=B2-C2\n\
                Groceries\t350\t325\t=B3-C3\n\
                Transport\t180\t160\t=B4-C4\n\
                Fun\t150\t185\t=B5-C5\n\
                Total\t=SUM(B2:B5)\t=SUM(C2:C5)\t=SUM(D2:D5)",
            looks: &[(Look::Money, cols(1, 3)), (Look::Loss, cols(3, 3))],
        }],
        chart: Some((ChartKind::Column, "Spending", 2, None)),
    },
    Template {
        name: "Invoice",
        about: "Multiply quantities by prices and total them",
        parts: &[Part {
            name: "Invoice",
            design: Design::Blue,
            footer: true,
            rows: "Item\tQuantity\tUnit Price\tAmount\n\
                Consulting\t4\t75\t=B2*C2\n\
                Materials\t1\t40\t=B3*C3\n\
                Delivery\t1\t15\t=B4*C4\n\
                Total\t\t\t=SUM(D2:D4)",
            looks: &[(Look::Money, cols(2, 3))],
        }],
        chart: Some((ChartKind::Donut, "Amounts", 3, Some(3))),
    },
    Template {
        name: "Checklist",
        about: "Check off tasks and see how far you are",
        parts: &[Part {
            name: "Checklist",
            design: Design::Orange,
            footer: true,
            rows: "Done\tTask\tNote\n\
                TRUE\tBook the venue\tConfirmed by phone\n\
                TRUE\tSend invitations\n\
                FALSE\tOrder food\tAsk about allergies\n\
                FALSE\tMake a playlist\n\
                FALSE\tDecorate\n\
                =IFERROR(COUNTIF(A2:A6,TRUE)/COUNTA(B2:B6),0)\tdone so far",
            looks: &[
                (Look::Checkbox, [0, 0, 1, 5]),
                (Look::Percent, [0, 0, 6, 6]),
                (Look::Centered, [0, 0, 0, 6]),
                (Look::Wide, cols(1, 2)),
            ],
        }],
        chart: None,
    },
    Template {
        name: "Planner",
        about: "Plan a week and add up its hours",
        parts: &[Part {
            name: "Week",
            design: Design::Teal,
            footer: true,
            rows: "Day\tHours\tPlan\n\
                Monday\t3\tPlanning\n\
                Tuesday\t4\tDeep work\n\
                Wednesday\t2\tTeam meeting\n\
                Thursday\t4\tDeep work\n\
                Friday\t3\tReview\n\
                Saturday\t0\tRest\n\
                Sunday\t0\tRest\n\
                Total\t=SUM(B2:B8)",
            looks: &[(Look::Wide, cols(2, 2))],
        }],
        chart: Some((ChartKind::Bar, "Hours", 1, None)),
    },
    Template {
        name: "Grades",
        about: "Turn scores into percentages and an average",
        parts: &[Part {
            name: "Grades",
            design: Design::Purple,
            footer: true,
            rows: "Assignment\tScore\tPossible\tPercent\n\
                Quiz\t18\t20\t=IFERROR(B2/C2,\"\")\n\
                Essay\t42\t50\t=IFERROR(B3/C3,\"\")\n\
                Project\t88\t100\t=IFERROR(B4/C4,\"\")\n\
                Exam\t27\t30\t=IFERROR(B5/C5,\"\")\n\
                Average\t\t\t=IFERROR(AVERAGE(D2:D5),\"\")",
            looks: &[(Look::Percent, cols(3, 3))],
        }],
        chart: Some((ChartKind::Bar, "Scores", 2, None)),
    },
    Template {
        name: "Trip",
        about: "Compare what a trip costs with your budget",
        parts: &[Part {
            name: "Trip",
            design: Design::Red,
            footer: true,
            rows: "Stop\tPlanned\tActual\tLeft\n\
                Train\t120\t112\t=B2-C2\n\
                Hotel\t260\t260\t=B3-C3\n\
                Museum\t40\t35\t=B4-C4\n\
                Boat tour\t80\t95\t=B5-C5\n\
                Total\t=SUM(B2:B5)\t=SUM(C2:C5)\t=SUM(D2:D5)",
            looks: &[(Look::Money, cols(1, 3)), (Look::Loss, cols(3, 3))],
        }],
        chart: Some((ChartKind::Bar, "Travel Costs", 2, None)),
    },
    Template {
        name: "Loan",
        about: "Select Years and drag the slider to compare monthly payments",
        parts: &[
            Part {
                name: "Loan",
                design: Design::Basic,
                footer: false,
                rows: "Detail\tValue\n\
                    Amount\t250000\n\
                    Annual rate\t5.5%\n\
                    Years\t30\n\
                    Monthly payment\t=-PMT(B3/12,B4*12,B2)\n\
                    Total interest\t=B5*B4*12-B2",
                looks: &[
                    (Look::Money, [1, 1, 1, 1]),
                    (Look::Slider([5.0, 40.0, 1.0]), [1, 1, 3, 3]),
                    (Look::Money, [1, 1, 4, 5]),
                    (Look::Wide, cols(0, 0)),
                ],
            },
            Part {
                name: "Balance",
                design: Design::Basic,
                footer: false,
                rows: "Year\tLeft to Pay\n\
                    Start\t=Loan::B2\n\
                    =\"Year \"&ROUND(Loan::B4*1/5,1)\t=ROUND(-FV(Loan::B3/12,Loan::B4*12*1/5,-Loan::B5,Loan::B2),2)\n\
                    =\"Year \"&ROUND(Loan::B4*2/5,1)\t=ROUND(-FV(Loan::B3/12,Loan::B4*12*2/5,-Loan::B5,Loan::B2),2)\n\
                    =\"Year \"&ROUND(Loan::B4*3/5,1)\t=ROUND(-FV(Loan::B3/12,Loan::B4*12*3/5,-Loan::B5,Loan::B2),2)\n\
                    =\"Year \"&ROUND(Loan::B4*4/5,1)\t=ROUND(-FV(Loan::B3/12,Loan::B4*12*4/5,-Loan::B5,Loan::B2),2)\n\
                    =\"Year \"&Loan::B4\t=ROUND(-FV(Loan::B3/12,Loan::B4*12*5/5,-Loan::B5,Loan::B2),2)",
                looks: &[(Look::Money, cols(1, 1))],
            },
        ],
        chart: Some((ChartKind::Area, "Left to Pay", 1, None)),
    },
    Template {
        name: "Inventory",
        about: "Track stock and see what to order",
        parts: &[Part {
            name: "Inventory",
            design: Design::Gray,
            footer: true,
            rows: "Item\tIn Stock\tMinimum\tTo Order\n\
                Notebooks\t12\t20\t=MAX(C2-B2,0)\n\
                Pens\t30\t20\t=MAX(C3-B3,0)\n\
                Folders\t5\t10\t=MAX(C4-B4,0)\n\
                Total\t=SUM(B2:B4)\t=SUM(C2:C4)\t=SUM(D2:D4)",
            looks: &[(Look::Need, cols(3, 3))],
        }],
        chart: Some((ChartKind::Column, "Stock", 2, None)),
    },
];

pub(super) struct Panel {
    page: own::Page,
    name: rune::TextEdit,
    error: Option<&'static str>,
    previous: Option<(String, bool)>,
    focused: Option<usize>,
    hovered: Option<usize>,
    tints: [Tint; ALL.len()],
}

impl Part {
    fn table(&self, money: Format) -> Table {
        let lines: Vec<Vec<&str>> = self.rows.lines().map(|l| l.split('\t').collect()).collect();
        let (cols, rows) = (lines[0].len() as u32, lines.len() as u32);
        let mut sheet = Sheet::default();
        sheet.header = true;
        for (r, line) in lines.iter().enumerate() {
            for (c, input) in line.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
                sheet.enter(Pos::new(c as u32, r as u32), input);
            }
        }
        for col in 0..cols {
            let number = |input: &&str| input.starts_with('=') || input.parse::<f64>().is_ok();
            if lines[1].get(col as usize).is_some_and(number) {
                let heading = Rect::cell(Pos::new(col, 0));
                sheet.restyle(heading, |style| style.align = Some(HAlign::Right));
            }
        }
        let mut bold = |row| {
            let whole = Rect::new(Pos::new(0, row), Pos::new(cols - 1, row));
            sheet.restyle(whole, |style| style.bold = true);
        };
        bold(0);
        if self.footer {
            bold(rows - 1);
        }
        let mut rules = vec![];
        for (look, [left, right, top, bottom]) in self.looks {
            let bottom = (*bottom).min(rows - 1);
            let area = Rect::new(Pos::new(*left, *top), Pos::new(*right, bottom));
            let mut format = |format| sheet.restyle(area, |style| style.format = format);
            let mut color = |test, tint| {
                rules.push(Rule {
                    area: [*left, *right, *top, bottom],
                    test,
                    values: vec!["0".into()],
                    fill: None,
                    color: Some(tint),
                    bold: false,
                });
            };
            match look {
                Look::Money => format(money),
                Look::Percent => format(Format::Percent),
                Look::Checkbox => format(Format::Checkbox),
                Look::Slider(limits) => {
                    let slider = NumericControl::new(NumericKind::Slider, *limits).unwrap();
                    sheet.restyle(area, |style| {
                        style.format = Format::Number;
                        style.control = Some(slider);
                    });
                }
                Look::Centered => sheet.restyle(area, |style| style.align = Some(HAlign::Center)),
                Look::Wide => (*left..=*right).for_each(|col| sheet.set_width(col, 150.0)),
                Look::Loss => color(Test::Less, Tint::Red),
                Look::Need => color(Test::More, Tint::Orange),
            }
        }
        let mut table = Table::new(self.name, sheet);
        (table.cols, table.rows, table.footer, table.rules) = (cols, rows, self.footer, rules);
        table.wear(self.design);
        table
    }
}

impl Template {
    /// Its tables stand below each other, and the chart to their right.
    fn canvas(&self, name: String, money: Format) -> Project {
        let tables: Vec<_> = self.parts.iter().map(|part| part.table(money)).collect();
        let (mut right, mut down) = (0.0_f32, 0.0);
        for table in &tables {
            let [w, h] = table.size();
            table.position.set([0.0, down]);
            (right, down) = (right.max(w + GAP), down + h + GAP);
        }
        let mut project = Project::new(name, tables);
        if let Some((kind, title, last, series)) = self.chart {
            let i = project.tables.len() - 1;
            let end = Pos::new(last, project.tables[i].rows - 1);
            let mut chart = Chart::new(i, Rect::new(Pos::new(0, 0), end), [right, 0.0]);
            (chart.kind, chart.series, chart.title) = (kind, series, Some(title.into()));
            project.charts.push(chart);
        }
        project.active = (0, Pos::new(0, 1));
        project.pan_to([EDGE; 2]);
        project
    }
}

fn unique(base: &str, taken: impl Fn(&str) -> bool) -> String {
    std::iter::once(base.to_owned())
        .chain((2..).map(|n| format!("{base} {n}")))
        .find(|name| !taken(name))
        .unwrap()
}

impl Canvas {
    pub(super) fn show_templates(&mut self, tx: &mut Tx) {
        // Resolve the designs once without building the eight example sheets on every draw.
        let mut swatch = Table::new("", Sheet::default());
        let tints = ALL.each_ref().map(|template| {
            swatch.wear(template.parts[0].design);
            swatch.tint
        });
        self.templates = Some(Panel {
            page: own::Page::BuiltIn,
            name: rune::TextEdit::new(""),
            error: None,
            previous: tx.focused().map(|key| (key.to_owned(), tx.focus_visible())),
            focused: Some(0),
            hovered: None,
            tints,
        });
        tx.focus("template-0", true);
        tx.instant();
    }

    fn start_copy(&mut self, mut project: Project, tx: &mut Tx) {
        self.templates = None;
        project.name = unique(&project.name, |n| {
            self.projects.iter().any(|p| names::same(&p.name, n))
        });
        let said = format!("Created “{}”.", project.name);
        self.open_new(project, tx);
        tx.announce(said, LiveRegion::Polite);
    }

    fn start_from(&mut self, template: &Template, tx: &mut Tx) {
        let mut money = Style::default();
        let command = self.settings.values.currency_command();
        if let Some(change) = crate::actions::style_change(&command, money, String::new) {
            change(&mut money);
        }
        let project = template.canvas(template.name.into(), money.format);
        self.start_copy(project, tx);
    }
}

fn close(s: &mut Canvas, tx: &mut Tx) {
    match s.templates.take().and_then(|panel| panel.previous) {
        Some((key, ring)) => tx.focus(key, ring),
        None => tx.blur(),
    }
    tx.instant();
}

pub(super) fn key(s: &mut Canvas, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        close(s, tx);
        return true;
    }
    false
}

fn amounts(t: &Theme, ink: Color) -> El {
    let center = [15.0, 15.0];
    let mut ring = Shape::new();
    let mut start = -FRAC_PI_2;
    for (end, color) in [
        (0.84, ink),
        (0.95, t.ink(Tint::Green)),
        (1.0, t.ink(Tint::Orange)),
    ] {
        let end = end * TAU - FRAC_PI_2;
        ring = ring.fill_path(
            &Path::arc(center, 14.5, start + 0.05, end - 0.05)
                .line_to(center)
                .close(),
            color,
        );
        start = end;
    }
    canvas(ring.rounded_rect([8.0, 8.0, 14.0, 14.0], 7.0, t.bg)).size(30.0, 30.0)
}

fn balance(ink: Color) -> El {
    let points = vec![
        [1.0, 2.0],
        [7.0, 4.5],
        [13.0, 8.0],
        [19.0, 12.5],
        [25.0, 19.0],
        [31.0, 28.0],
    ];
    let area = points[1..]
        .iter()
        .copied()
        .fold(Path::new().move_to(points[0]), Path::line_to)
        .line_to([1.0, 28.0])
        .close();
    canvas(
        Shape::new()
            .fill_path(&area, ink.alpha(0.28))
            .stroke(points, 2.0, ink),
    )
    .size(32.0, 30.0)
}

/// The tables and chart in miniature.
fn picture(t: &Theme, template: &Template, tint: Tint) -> El {
    let ink = t.ink(tint);
    let paper = |w, h| col().size(w, h).radius(4.0).fill(t.bg).border(0.5, t.edge);
    let heading = |h| {
        el().w_full()
            .h(h)
            .corners([4.0, 4.0, 0.0, 0.0])
            .fill(ink.alpha(0.55))
    };
    let dash = |w, color| el().size(w, 3.0).radius(1.5).fill(color);
    let label = t.muted.alpha(0.5);
    let value = t.muted.alpha(0.3);
    let pair = |w, amount, color| {
        row()
            .w_full()
            .px(5.0)
            .justify_between()
            .child(dash(w, label))
            .child(dash(amount, color))
    };
    let sheet = match template.chart {
        None => paper(76.0, 48.0).gap(3.0).child(heading(8.0)).children(
            [38.0, 47.0, 34.0].into_iter().enumerate().map(|(i, w)| {
                let done = i < 2;
                let check = el()
                    .size(9.0, 9.0)
                    .radius(2.0)
                    .center()
                    .fill(if done { ink } else { t.bg })
                    .border(1.0, ink)
                    .children(done.then(|| icon(&icons::CHECK, 10.0).color(t.bg)));
                row()
                    .pl(5.0)
                    .items_center()
                    .gap(6.0)
                    .child(check)
                    .child(dash(w, if done { value } else { label }))
            }),
        ),
        Some((ChartKind::Area, ..)) => col().gap(4.0).children([21.0, 15.0].map(|w| {
            paper(56.0, 22.0)
                .gap(3.0)
                .child(heading(6.0))
                .child(pair(w, 12.0, value))
                .child(pair(w - 4.0, 15.0, value))
        })),
        Some((ChartKind::Donut, ..)) => paper(56.0, 48.0)
            .gap(4.5)
            .child(heading(9.0))
            .children([23.0, 17.0, 20.0].map(|w| pair(w, 9.0, value)))
            .child(pair(12.0, 15.0, ink)),
        _ => paper(56.0, 48.0)
            .gap(4.5)
            .child(heading(9.0))
            .children((0..4).map(|_| {
                row()
                    .w_full()
                    .px(5.0)
                    .gap(5.0)
                    .child(dash(12.0, label))
                    .child(el().grow(1.0))
                    .child(dash(8.0, value))
                    .child(dash(8.0, value))
            })),
    };
    let chart = template.chart.as_ref().map(|(kind, ..)| {
        let drawing = match kind {
            ChartKind::Donut => amounts(t, ink),
            ChartKind::Area => balance(ink),
            ChartKind::Bar => col()
                .gap(3.0)
                .children([26.0, 16.0, 21.0, 9.0].map(|w| el().size(w, 5.0).radius(1.0).fill(ink))),
            _ => row().gap(3.0).items_end().children(
                [12.0, 26.0, 18.0, 22.0].map(|h| el().size(6.0, h).radius(1.0).fill(ink)),
            ),
        };
        paper(44.0, 48.0).center().child(drawing)
    });
    row()
        .h(48.0)
        .gap(6.0)
        .child(sheet)
        .children(chart)
        .inert()
        .a11y_hidden()
}

fn card(t: &Theme, i: usize, tint: Tint) -> El {
    let template = &ALL[i];
    ui::button(t, &format!("template-{i}"), template.name)
        .label(format!("{}. {}.", template.name, template.about))
        .help("")
        .focus_ring(2.0, 1.0, t.accent)
        .tab_always(true)
        .press_on_return()
        .h(94.0)
        .grow(1.0)
        .flex_basis(0.0)
        .center()
        .radius(8.0)
        .fill(t.field)
        .child(
            col()
                .items_center()
                .gap(8.0)
                .child(picture(t, template, tint))
                .child(text(template.name).font(font(13.0, 500.0)).color(t.text)),
        )
        .on_focus_change(move |s: &mut Canvas, on, _| {
            if let Some(panel) = &mut s.templates
                && (on || panel.focused == Some(i))
            {
                panel.focused = on.then_some(i);
                panel.hovered = None;
            }
        })
        .on_hover_change(move |s: &mut Canvas, on, _| {
            if let Some(panel) = &mut s.templates
                && (on || panel.hovered == Some(i))
            {
                panel.hovered = on.then_some(i);
            }
        })
        .on_press(move |s: &mut Canvas, tx: &mut Tx| s.start_from(&ALL[i], tx))
}

fn builtins(panel: &Panel, t: &Theme) -> El {
    let about = panel.hovered.or(panel.focused).map_or("", |i| ALL[i].about);
    let cards = [0, 4].map(|first| {
        row()
            .w_full()
            .gap(10.0)
            .children((first..first + 4).map(|i| card(t, i, panel.tints[i])))
    });
    let cancel = ui::button(t, "templates-cancel", "Cancel")
        .tab_always(true)
        .focus_ring(2.0, 1.0, t.accent)
        .press_on_return()
        .px(10.0)
        .min_w(72.0)
        .fill(t.field)
        .child(text("Cancel").font(font(13.0, 400.0)).color(t.text))
        .on_press(close);
    let title = text("Choose a Template")
        .font(font(15.0, 600.0))
        .color(t.text);
    let mine = super::panel_controls::button(t, "my-templates", "My Templates", false);
    let header = row().w_full().items_center().justify_between().child(title);
    col()
        .w_full()
        .gap(12.0)
        .child(header.child(mine.on_press(Canvas::my_templates)))
        .child(col().w_full().gap(10.0).directional_focus().children(cards))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(12.0)
                .child(
                    text(about)
                        .key("template-about")
                        .font(font(13.0, 400.0))
                        .color(t.muted)
                        .grow(1.0)
                        .min_w(0.0)
                        .a11y_hidden(),
                )
                .child(cancel),
        )
}

pub(super) fn view(s: &Canvas, t: &Theme, width: f32, height: f32) -> Option<El> {
    let panel = s.templates.as_ref()?;
    let (title, body) =
        own::body(s, panel, t, height).unwrap_or_else(|| ("Choose a Template", builtins(panel, t)));
    Some(
        el().absolute(0.0, 0.0).size(width, height).center().child(
            ui::panel(t)
                .key("templates-panel")
                .role("dialog")
                .label(title)
                .w(600.0_f32.min(width - 24.0))
                .padding(16.0)
                .modal_tx(true, close)
                .on_key(key)
                .child(body),
        ),
    )
}
