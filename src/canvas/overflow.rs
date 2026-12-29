//! What a cell shows when its column is too narrow. Text runs on over empty neighbors, as on
//! paper. A number never loses digits at its edge, where nobody would notice: without a format
//! it gives up decimals first, and with one, or if that isn't enough, it shows ###.

use super::view::alignment;
use super::{Project, controls};
use crate::engine::{Format, HAlign, Pos, Style, Value};
use crate::grid::squeeze;
use crate::theme::styled_width;
use std::ops::Range;

/// Space on both sides of a cell's text.
const PADDING: f32 = 18.0;

#[derive(Debug, PartialEq)]
pub(super) enum Fit {
    Whole,
    /// A number with fewer digits, or none.
    Short(String),
    /// How far left of its column it starts, and how wide it may get.
    Over(f32, f32),
    /// The end fades out.
    Cut,
}

/// `cols` are the columns it may run over, and `busy` is a cell someone types in.
pub(super) fn fit(
    p: &Project,
    (i, at): (usize, Pos),
    (value, shown): (&Value, &str),
    style: &Style,
    cols: &Range<u32>,
    busy: Option<Pos>,
) -> Fit {
    let table = &p.tables[i];
    let sheet = &table.sheet;
    let [own, _] = table.cell_size(at);
    let padding = PADDING
        + if style.control.is_some() && p.active == (i, at) {
            26.0
        } else {
            0.0
        };
    let need = styled_width(shown, style);
    if need <= own - padding {
        return Fit::Whole;
    }
    if let Value::Num(n) = value {
        let format = p.results.format(i, at);
        let width = |s: &str| styled_width(s, style);
        let short = squeeze(*n, format, style.decimals, own - padding, width);
        return match short == shown {
            true => Fit::Whole,
            false => Fit::Short(short),
        };
    }
    let free = |c: u32| {
        if !table.col_visible(c) {
            return true;
        }
        let at = Pos::new(c, at.row);
        let blank = sheet.input(at).is_empty() && p.results.value(i, at) == Value::Empty;
        blank
            && table.area(at).is_single()
            && busy != Some(at)
            && !controls::known(sheet.style(at).format)
            && sheet.style(at).control.is_none()
    };
    let side = alignment(style.align, value);
    let merged = !table.area(at).is_single();
    if merged || side == HAlign::Center || matches!(style.format, Format::Menu(_)) {
        return Fit::Cut;
    }
    let (mut left, mut width, mut c) = (0.0, own, at.col);
    while need > width - PADDING {
        let next = match side {
            HAlign::Right => c.checked_sub(1),
            _ => Some(c + 1),
        };
        let Some(next) = next.filter(|c| cols.contains(c) && free(*c)) else {
            break;
        };
        width += table.width(next);
        if side == HAlign::Right {
            left -= table.width(next);
        }
        c = next;
    }
    if width > own {
        Fit::Over(left, width)
    } else {
        Fit::Cut
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Canvas;
    use crate::engine::Sheet;

    const LONG: &str = "Everything we spent on the trip";

    /// How each cell of one row of four columns, 100 points wide, shows its contents.
    fn row(cells: [&str; 4], side: Option<HAlign>) -> Vec<Fit> {
        let mut s = Canvas::new();
        let p = s.project_mut();
        let mut sheet = Sheet::default();
        for (c, input) in (0..).zip(cells) {
            sheet.set_width(c, 100.0);
            sheet.enter(Pos::new(c, 0), input);
            sheet.restyle(crate::engine::Rect::cell(Pos::new(c, 0)), |style| {
                style.align = side;
            });
        }
        p.tables[0].sheet = sheet;
        (p.tables[0].rows, p.tables[0].cols) = (1, 4);
        p.recalculate();
        let fit = |c| {
            let at = Pos::new(c, 0);
            let (value, shown) = (p.results.value(0, at), p.results.display(0, at));
            let style = p.tables[0].sheet.style(at);
            fit(p, (0, at), (&value, &shown), &style, &(0..4), None)
        };
        (0..4).map(fit).collect()
    }

    #[test]
    fn text_runs_over_empty_neighbors_until_it_has_room() {
        use Fit::{Cut, Over, Whole};
        let right = Some(HAlign::Right);
        assert_eq!(row([LONG, "", "", ""], None)[0], Over(0.0, 300.0));
        assert_eq!(row([LONG, "", "x", ""], None)[0], Over(0.0, 200.0));
        assert_eq!(row([LONG, "x", "", ""], None), [Cut, Whole, Whole, Whole]);
        assert_eq!(row(["", "", "", LONG], None)[3], Cut);
        assert_eq!(row(["", "", "", LONG], right)[3], Over(-200.0, 300.0));
        // A formula without a result isn't an empty neighbor.
        assert_eq!(row([LONG, "=\"\"", "", ""], None)[0], Cut);
        assert_eq!(row([LONG, "", "", ""], Some(HAlign::Center))[0], Cut);
    }

    #[test]
    fn a_number_gives_up_decimals_and_then_shows_that_it_does_not_fit() {
        let short = |s: &str| Fit::Short(s.into());
        let fits = row(
            ["1234.56789123", "$123456789.5", "12345678901234", "1234.5"],
            None,
        );
        assert_eq!(fits[0], short("1234.56789"));
        assert_eq!((&fits[1], &fits[3]), (&short("###"), &Fit::Whole));
        assert!(
            matches!(&fits[2], Fit::Short(s) if s == "###"),
            "{:?}",
            fits[2]
        );
        assert_eq!(
            row(["", "1234567.123456", "", ""], None)[1],
            short("1234567.12")
        );
    }
}
