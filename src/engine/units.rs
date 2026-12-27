//! Excel’s unit names, in SI units (information is measured in bits).

use super::value::ErrorKind;

const POINT: f64 = 0.0254 / 72.0;
const PICA: f64 = 0.0254 / 6.0;

// Names are case-sensitive; a vertical bar separates equivalent spellings.
const UNITS: &[(&str, u8, f64, bool)] = &[
    ("g", 0, 0.001, true),
    ("sg", 0, 14.59390293720636, false),
    ("lbm", 0, 0.45359237, false),
    ("u", 0, 1.66053906892e-27, true),
    ("ozm", 0, 0.028349523125, false),
    ("grain", 0, 0.00006479891, false),
    ("cwt|shweight", 0, 45.359237, false),
    ("uk_cwt|lcwt|hweight", 0, 50.80234544, false),
    ("stone", 0, 6.35029318, false),
    ("ton", 0, 907.18474, false),
    ("uk_ton|LTON|brton", 0, 1016.0469088, false),
    ("m", 1, 1.0, true),
    ("mi", 1, 1609.344, false),
    ("Nmi", 1, 1852.0, false),
    ("in", 1, 0.0254, false),
    ("ft", 1, 0.3048, false),
    ("yd", 1, 0.9144, false),
    ("ang", 1, 1e-10, true),
    ("ell", 1, 1.143, false),
    ("ly", 1, 9460730472580800.0, true),
    ("parsec|pc", 1, 3.085677581491367e16, true),
    ("Picapt|Pica", 1, POINT, false),
    ("pica", 1, PICA, false),
    ("survey_mi", 1, 6336000.0 / 3937.0, false),
    ("yr", 2, 31557600.0, false),
    ("d|day", 2, 86400.0, false),
    ("hr", 2, 3600.0, false),
    ("mn|min", 2, 60.0, false),
    ("sec|s", 2, 1.0, true),
    ("Pa|p", 3, 1.0, true),
    ("atm|at", 3, 101325.0, true),
    ("mmHg", 3, 133.322387415, true),
    ("psi", 3, 6894.757293168361, false),
    ("Torr", 3, 101325.0 / 760.0, true),
    ("N", 4, 1.0, true),
    ("dyn|dy", 4, 1e-5, true),
    ("lbf", 4, 4.4482216152605, false),
    ("pond", 4, 0.00980665, true),
    ("J", 5, 1.0, true),
    ("e", 5, 1e-7, true),
    ("c", 5, 4.184, true),
    ("cal", 5, 4.1868, true),
    ("eV|ev", 5, 1.602176634e-19, true),
    ("HPh|hh", 5, 2684519.5376961727, false),
    ("Wh|wh", 5, 3600.0, true),
    ("flb", 5, 1.3558179483314004, false),
    ("BTU|btu", 5, 1055.05585262, false),
    ("HP|h", 6, 745.6998715822702, false),
    ("PS", 6, 735.49875, false),
    ("W|w", 6, 1.0, true),
    ("T", 7, 1.0, true),
    ("ga", 7, 1e-4, true),
    ("K|kel", 8, 1.0, true),
    ("C|cel", 8, 1.0, true),
    ("L|l|lt", 9, 0.001, true),
    ("tsp", 9, 4.92892159375e-6, false),
    ("tspm", 9, 5e-6, false),
    ("tbs", 9, 14.78676478125e-6, false),
    ("oz", 9, 29.5735295625e-6, false),
    ("cup", 9, 236.5882365e-6, false),
    ("pt|us_pt", 9, 473.176473e-6, false),
    ("uk_pt", 9, 568.26125e-6, false),
    ("qt", 9, 946.352946e-6, false),
    ("uk_qt", 9, 1136.5225e-6, false),
    ("gal", 9, 0.003785411784, false),
    ("uk_gal", 9, 0.00454609, false),
    ("ang3|ang^3", 9, 1e-30, true),
    ("barrel", 9, 0.158987294928, false),
    ("bushel", 9, 0.03523907016688, false),
    ("ft3|ft^3", 9, 0.028316846592, false),
    ("in3|in^3", 9, 0.000016387064, false),
    ("ly3|ly^3", 9, 8.467866646237152e47, true),
    ("m3|m^3", 9, 1.0, true),
    ("mi3|mi^3", 9, 4168181825.44058, false),
    ("yd3|yd^3", 9, 0.764554857984, false),
    ("Nmi3|Nmi^3", 9, 6352182208.0, false),
    (
        "Picapt3|Picapt^3|Pica3|Pica^3",
        9,
        POINT * POINT * POINT,
        false,
    ),
    ("pica3|pica^3", 9, PICA * PICA * PICA, false),
    ("GRT|regton", 9, 2.8316846592, false),
    ("MTON", 9, 1.13267386368, false),
    ("uk_acre", 10, 4046.8564224, false),
    ("us_acre", 10, 4046.872609874252, false),
    ("ang2|ang^2", 10, 1e-20, true),
    ("ar", 10, 100.0, true),
    ("ft2|ft^2", 10, 0.09290304, false),
    ("ha", 10, 10000.0, true),
    ("in2|in^2", 10, 0.00064516, false),
    ("ly2|ly^2", 10, 8.950542107481895e31, true),
    ("m2|m^2", 10, 1.0, true),
    ("Morgen", 10, 2500.0, false),
    ("mi2|mi^2", 10, 2589988.110336, false),
    ("Nmi2|Nmi^2", 10, 3429904.0, false),
    ("Picapt2|Picapt^2|Pica2|Pica^2", 10, POINT * POINT, false),
    ("pica2|pica^2", 10, PICA * PICA, false),
    ("yd2|yd^2", 10, 0.83612736, false),
    ("bit", 11, 1.0, true),
    ("byte", 11, 8.0, true),
    ("admkn", 12, 1853.184 / 3600.0, false),
    ("kn", 12, 1852.0 / 3600.0, false),
    ("m/h|m/hr", 12, 1.0 / 3600.0, true),
    ("m/s|m/sec", 12, 1.0, true),
    ("mph", 12, 0.44704, false),
];

const PREFIXES: &[(&str, f64)] = &[
    ("da", 1e1),
    ("ki", 1024.0),
    ("Mi", 1048576.0),
    ("Gi", 1073741824.0),
    ("Ti", 1099511627776.0),
    ("Pi", 1125899906842624.0),
    ("Ei", 1152921504606846976.0),
    ("Zi", 1180591620717411303424.0),
    ("Yi", 1208925819614629174706176.0),
    ("Y", 1e24),
    ("Z", 1e21),
    ("E", 1e18),
    ("P", 1e15),
    ("T", 1e12),
    ("G", 1e9),
    ("M", 1e6),
    ("k", 1e3),
    ("h", 1e2),
    ("e", 1e1),
    ("d", 1e-1),
    ("c", 1e-2),
    ("m", 1e-3),
    ("u", 1e-6),
    ("n", 1e-9),
    ("p", 1e-12),
    ("f", 1e-15),
    ("a", 1e-18),
    ("z", 1e-21),
    ("y", 1e-24),
];

fn lookup(name: &str) -> Option<(u8, f64, bool)> {
    UNITS
        .iter()
        .find(|u| u.0.split('|').any(|n| n == name))
        .map(|u| (u.1, u.2, u.3))
}

fn unit(name: &str) -> Option<(u8, f64, f64)> {
    match name {
        "C" | "cel" => return Some((8, 1.0, 0.0)),
        "F" | "fah" => return Some((8, 5.0 / 9.0, -32.0 * (5.0 / 9.0))),
        "Rank" => return Some((8, 5.0 / 9.0, -273.15)),
        "Reau" => return Some((8, 1.25, 0.0)),
        _ => (),
    }
    if let Some((group, scale, _)) = lookup(name) {
        return Some((group, scale, if group == 8 { -273.15 } else { 0.0 }));
    }
    PREFIXES.iter().find_map(|(prefix, factor)| {
        let rest = name.strip_prefix(prefix)?;
        let (group, scale, allowed) = lookup(rest)?;
        if !allowed || prefix.ends_with('i') && group != 11 {
            return None;
        }
        let power = if rest.ends_with('2') {
            2
        } else if rest.ends_with('3') {
            3
        } else {
            1
        };
        Some((group, scale * factor.powi(power), unit(rest)?.2))
    })
}

pub(super) fn convert(number: f64, from: &str, to: &str) -> Result<f64, ErrorKind> {
    let (a, scale_a, offset_a) = unit(from).ok_or(ErrorKind::NA)?;
    let (b, scale_b, offset_b) = unit(to).ok_or(ErrorKind::NA)?;
    if a != b {
        return Err(ErrorKind::NA);
    }
    Ok(if offset_a == offset_b {
        number * (scale_a / scale_b)
    } else {
        (number * scale_a + offset_a - offset_b) / scale_b
    })
}
