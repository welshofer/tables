//! Figures about countries, straight from the World Bank. No model touches the numbers.

use super::facts::{Fact, Found, Kind};
use super::service;
use crate::canvas::count;
use crate::engine::date;
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const HOST: &str = "https://api.worldbank.org/v2";
const LOST: &str = "Couldn’t reach the World Bank. Try again in a moment.";
/// More countries than this stand below each other, with the years side by side.
const BESIDE: usize = 12;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Args {
    search: Option<String>,
    indicator: Option<String>,
    countries: Vec<String>,
    from: Option<i64>,
    to: Option<i64>,
    top: Option<usize>,
    lowest: bool,
    table: Option<String>,
    canvas: Option<String>,
}

pub(super) fn tool() -> Json {
    crate::mcp::tool(
        "country_data",
        "Official figures about countries from the World Bank, exactly as published: about 1,500 \
         indicators such as GDP, population, inflation, life expectancy, unemployment or CO2 \
         emissions, by year since 1960, for 217 countries and territories. They go into a new \
         table with the source below it. It costs nothing. First find the indicator with search, \
         unless you are sure of its code. It has no monthly figures and none for states or cities.",
        false,
        &[],
        json!({
            "search": {"type": "string", "description": "Words of the topic in English, such as “gdp per capita”. Returns indicators with their codes, and nothing else happens."},
            "indicator": {"type": "string", "description": "A code from search, such as NY.GDP.MKTP.CD."},
            "countries": {"type": "array", "items": {"type": "string"}, "description": "ISO codes such as DEU, FRA, USA. Default: all countries."},
            "from": {"type": "integer", "minimum": 1960, "maximum": 2100, "description": "The first year. Without from and to, each country gets its latest figure."},
            "to": {"type": "integer", "minimum": 1960, "maximum": 2100, "description": "The last year. Default: the latest one, or from if only that is given."},
            "top": {"type": "integer", "minimum": 1, "maximum": 217, "description": "Only so many countries, those with the highest figures. For latest figures or a single year."},
            "lowest": {"type": "boolean", "description": "With top: those with the lowest figures instead."},
            "table": {"type": "string", "description": "The name of the new table. Leave it out to only get the figures for an answer."},
            "canvas": {"type": "string", "description": "Canvas id or name. Default: the open canvas."}
        }),
    )
}

fn get(path: &str) -> Result<Json, String> {
    let mut response = service::http(2)
        .get(format!("{HOST}/{path}"))
        .call()
        .map_err(|_| LOST)?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(32 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| LOST)?;
    serde_json::from_slice(&bytes).map_err(|_| LOST.into())
}

/// Every indicator of the main collection, by code.
fn indicators() -> Result<&'static BTreeMap<String, String>, String> {
    static ALL: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    if let Some(all) = ALL.get() {
        return Ok(all);
    }
    let list = get("source/2/indicator?format=json&per_page=5000")?;
    let all: BTreeMap<_, _> = pairs(&list[1], "id", "name").collect();
    if all.is_empty() {
        return Err(LOST.into());
    }
    Ok(ALL.get_or_init(|| all))
}

fn pairs<'a>(
    list: &'a Json,
    key: &'a str,
    name: &'a str,
) -> impl Iterator<Item = (String, String)> + 'a {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(move |item| {
            Some((
                item[key].as_str()?.to_owned(),
                item[name].as_str()?.trim().to_owned(),
            ))
        })
}

/// The indicators for some words, the most general ones first.
fn matching<'a>(all: &'a BTreeMap<String, String>, words: &str) -> Vec<(&'a str, &'a str)> {
    let stem = |word: &str| {
        let word = word.to_lowercase();
        word.strip_suffix('s')
            .filter(|w| w.len() > 3)
            .unwrap_or(&word)
            .to_owned()
    };
    let wanted: Vec<_> = words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1 && !matches!(*w, "of" | "the" | "by" | "in" | "per" | "and"))
        .map(stem)
        .collect();
    let mut found: Vec<_> = all
        .iter()
        .filter_map(|(code, name)| {
            let text = name.to_lowercase();
            let hits = wanted
                .iter()
                .filter(|word| text.contains(word.as_str()))
                .count();
            (hits > 0).then_some((
                wanted.len() - hits,
                name.len(),
                code.as_str(),
                name.as_str(),
            ))
        })
        .collect();
    found.sort();
    found
        .into_iter()
        .take(25)
        .map(|(_, _, code, name)| (code, name))
        .collect()
}

struct Country {
    code: String,
    short: String,
    name: String,
    group: bool,
}

fn countries() -> Result<Vec<Country>, String> {
    let list = get("country?format=json&per_page=400")?;
    let text = |c: &Json, key: &str| c[key].as_str().unwrap_or_default().trim().to_owned();
    let all = list[1].as_array().into_iter().flatten().map(|c| Country {
        code: text(c, "id"),
        short: text(c, "iso2Code"),
        name: text(c, "name"),
        group: c["region"]["value"] == "Aggregates",
    });
    let all: Vec<_> = all.collect();
    match all.is_empty() {
        true => Err(LOST.into()),
        false => Ok(all),
    }
}

fn chosen<'a>(all: &'a [Country], wanted: &[String]) -> Result<Vec<&'a Country>, String> {
    if wanted.is_empty() {
        return Ok(all.iter().filter(|c| !c.group).collect());
    }
    let mut unknown = vec![];
    let mut out: Vec<&Country> = vec![];
    for name in wanted {
        let same = |text: &str| text.eq_ignore_ascii_case(name.trim());
        let found = all
            .iter()
            .find(|c| same(&c.code) || same(&c.short) || same(&c.name));
        match found {
            Some(c) if out.iter().all(|other| other.code != c.code) => out.push(c),
            Some(_) => {}
            None => unknown.push(name.as_str()),
        }
    }
    match unknown.is_empty() {
        true => Ok(out),
        false => Err(format!(
            "The World Bank has no country {}. Use ISO codes such as DEU. Taiwan isn’t in its data.",
            unknown.join(", ")
        )),
    }
}

fn kind(name: &str) -> Kind {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    match () {
        _ if has(&["us$", "current usd", "u.s. dollar"]) => Kind::Money("$".into()),
        _ if has(&["(%", "% of", "annual %"]) => Kind::Percent,
        _ => Kind::Number,
    }
}

pub(super) fn run(args: &Json) -> Result<Found, String> {
    let a: Args = serde_json::from_value(args.clone()).map_err(|e| e.to_string())?;
    let all = indicators()?;
    let Some(code) = a.indicator.clone() else {
        let words = a
            .search
            .as_deref()
            .ok_or("Give words to search for, or an indicator.")?;
        let found = matching(all, words);
        if found.is_empty() {
            return Err("The World Bank has no indicator with these words. Try more general ones, or use another source.".into());
        }
        let list = found
            .iter()
            .map(|(code, name)| json!({"code": code, "name": name}));
        return Ok(Found {
            title: "Looked for figures at the World Bank".into(),
            reply: json!({"indicators": list.collect::<Vec<_>>(),
                "next": "Call country_data with the indicator that fits."}),
            ..Found::default()
        });
    };
    let name = all
        .get(&code)
        .ok_or_else(|| format!("There is no indicator {code}. Find the right one with search."))?;
    let years = match (a.from, a.to) {
        (None, None) => None,
        (Some(from), Some(to)) if from > to => return Err("from has to be before to.".into()),
        (from, to) => Some((from.unwrap_or(1960), to.unwrap_or(from.unwrap_or(1960)))),
    };
    let every = countries()?;
    let wanted = chosen(&every, &a.countries)?;
    let codes: Vec<_> = wanted.iter().map(|c| c.code.as_str()).collect();
    let which = match a.countries.is_empty() {
        true => "all".into(),
        false => codes.join(";"),
    };
    let when = match years {
        None => "mrnev=1".into(),
        Some((from, to)) => format!("date={from}:{to}"),
    };
    let data = get(&format!(
        "country/{which}/indicator/{code}?format=json&per_page=32000&{when}"
    ))?;
    let figures: BTreeMap<(String, i64), f64> = data[1]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let code = item["countryiso3code"].as_str()?.to_owned();
            Some((
                (code, item["date"].as_str()?.parse().ok()?),
                item["value"].as_f64()?,
            ))
        })
        .collect();
    let updated = data[0]["lastupdated"].as_str().unwrap_or_default();
    table(a, &code, name, &wanted, &figures, years, updated)
}

fn table(
    a: Args,
    code: &str,
    name: &str,
    wanted: &[&Country],
    figures: &BTreeMap<(String, i64), f64>,
    years: Option<(i64, i64)>,
    updated: &str,
) -> Result<Found, String> {
    let kind = kind(name);
    let of = |c: &Country| figures.range((c.code.clone(), 0)..=(c.code.clone(), 9999));
    let (some, none): (Vec<&Country>, Vec<&Country>) =
        wanted.iter().copied().partition(|c| of(c).next().is_some());
    if some.is_empty() {
        return Err(format!(
            "The World Bank has no figures for this: {name}. Try other years or countries."
        ));
    }
    let number = |n: Option<&f64>| Fact::from(n.map_or(Json::Null, |n| json!(n)));
    let single = years.is_none_or(|(from, to)| from == to);
    let mut left = 0;
    let (columns, rows): (Vec<_>, Vec<Vec<Fact>>) = if single {
        let mut list: Vec<_> = some
            .iter()
            .filter_map(|c| {
                of(c)
                    .next_back()
                    .map(|((_, year), n)| (c.name.as_str(), *n, *year))
            })
            .collect();
        if a.top.is_some() || a.countries.is_empty() {
            list.sort_by(|a, b| b.1.total_cmp(&a.1));
        }
        if a.lowest {
            list.reverse();
        }
        let all = list.len();
        list.truncate(a.top.unwrap_or(all));
        left = all - list.len();
        let rows = list.iter().map(|(country, n, year)| {
            vec![json!(country).into(), json!(n).into(), json!(year).into()]
        });
        let columns = vec![
            ("Country".into(), Kind::Text),
            (name.to_owned(), kind),
            ("Year".into(), Kind::Plain),
        ];
        (columns, rows.collect())
    } else {
        let mut span: Vec<_> = some
            .iter()
            .flat_map(|c| of(c))
            .map(|((_, year), _)| *year)
            .collect();
        span.sort_unstable();
        span.dedup();
        let at = |c: &Country, year: i64| number(figures.get(&(c.code.clone(), year)));
        if some.len() <= BESIDE {
            let mut columns = vec![("Year".to_owned(), Kind::Plain)];
            columns.extend(some.iter().map(|c| (c.name.clone(), kind.clone())));
            let rows = span.iter().map(|&year| {
                let mut row = vec![json!(year).into()];
                row.extend(some.iter().map(|c| at(c, year)));
                row
            });
            (columns, rows.collect())
        } else {
            let mut columns = vec![("Country".to_owned(), Kind::Text)];
            columns.extend(span.iter().map(|year| (year.to_string(), kind.clone())));
            let rows = some.iter().map(|c| {
                let mut row = vec![json!(c.name).into()];
                row.extend(span.iter().map(|&year| at(c, year)));
                row
            });
            (columns, rows.collect())
        }
    };
    let day = date::parse(updated).and_then(|day| date::pattern(day, "mmmm d, yyyy"));
    let caption = format!("Source: World Bank, {code}, CC BY 4.0");
    let about = format!(
        "The World Bank: World Development Indicators: {name} ({code}). Updated {}. Unchanged. \
         License: CC BY 4.0. https://data.worldbank.org/indicator/{code}",
        day.as_deref().unwrap_or(updated)
    );
    let shown = |rows: &[Vec<Fact>]| -> Vec<Vec<Json>> {
        rows.iter()
            .map(|row| row.iter().map(|f| f.value.clone()).collect())
            .collect()
    };
    let mut reply = json!({"indicator": name, "columns": columns.iter().map(|(name, _)| name).collect::<Vec<_>>(),
        "rows": rows.len(), "source": about});
    if !none.is_empty() {
        reply["no_figures_for"] = json!(none.iter().map(|c| &c.name).collect::<Vec<_>>());
    }
    if a.countries.is_empty() {
        reply["remark"] = json!("Taiwan isn’t in the World Bank’s data. Say so if it matters.");
    }
    if left > 0 {
        reply["countries_not_shown"] = json!(left);
    }
    match a.table {
        Some(_) => reply["first_rows"] = json!(shown(&rows[..rows.len().min(5)])),
        None => reply["figures"] = json!(shown(&rows[..rows.len().min(300)])),
    }
    Ok(Found {
        title: format!("Got {} from the World Bank", count(rows.len(), "row")),
        table: a.table,
        canvas: a.canvas,
        columns,
        rows,
        links: vec![],
        caption,
        about,
        reply,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Vec<Country> {
        [
            ("DEU", "DE", "Germany"),
            ("FRA", "FR", "France"),
            ("CUB", "CU", "Cuba"),
            ("EUU", "EU", "European Union"),
        ]
        .map(|(code, short, name)| Country {
            code: code.into(),
            short: short.into(),
            name: name.into(),
            group: code == "EUU",
        })
        .into()
    }

    fn made(args: Json, years: Option<(i64, i64)>) -> Found {
        let figures = [
            ("DEU", 2024, 4.7e12),
            ("DEU", 2025, 5.1e12),
            ("FRA", 2025, 3.4e12),
        ];
        let figures = figures
            .map(|(code, year, n)| ((code.to_owned(), year), n))
            .into();
        let (all, a) = (some(), serde_json::from_value::<Args>(args).unwrap());
        let wanted = chosen(&all, &a.countries).unwrap();
        table(
            a,
            "NY.GDP.MKTP.CD",
            "GDP (current US$)",
            &wanted,
            &figures,
            years,
            "2026-12-16",
        )
        .unwrap()
    }

    fn values(found: &Found) -> Json {
        json!(
            found
                .rows
                .iter()
                .map(|r| r.iter().map(|f| &f.value).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        )
    }

    #[test]
    fn the_latest_figures_come_with_their_year_and_the_highest_first() {
        let found = made(json!({"table": "GDP"}), None);
        assert_eq!(
            values(&found),
            json!([["Germany", 5.1e12, 2025], ["France", 3.4e12, 2025]])
        );
        assert_eq!(found.reply["no_figures_for"], json!(["Cuba"]));
        assert_eq!(found.columns[1].1, Kind::Money("$".into()));
        assert_eq!(
            found.caption,
            "Source: World Bank, NY.GDP.MKTP.CD, CC BY 4.0"
        );
        assert!(
            found
                .about
                .contains("GDP (current US$) (NY.GDP.MKTP.CD). Updated December 16, 2026.")
        );
        let lowest = made(json!({"top": 1, "lowest": true}), None);
        assert_eq!(values(&lowest), json!([["France", 3.4e12, 2025]]));
        assert_eq!(lowest.reply["countries_not_shown"], 1);
    }

    #[test]
    fn a_few_countries_over_time_stand_side_by_side_for_a_chart() {
        let found = made(
            json!({"countries": ["fr", "Germany"], "table": "GDP"}),
            Some((2024, 2025)),
        );
        assert_eq!(
            values(&found),
            json!([[2024, null, 4.7e12], [2025, 3.4e12, 5.1e12]])
        );
        let heads: Vec<_> = found
            .columns
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(heads, ["Year", "France", "Germany"]);
    }

    #[test]
    fn unknown_countries_are_said_and_general_indicators_come_first() {
        let all = some();
        let why = chosen(&all, &["TWN".into()]).err().unwrap();
        assert!(why.contains("TWN") && why.contains("Taiwan"), "{why}");
        assert_eq!(chosen(&all, &[]).unwrap().len(), 3);
        let names = [
            ("A", "GDP (current US$)"),
            ("B", "GDP growth (annual %)"),
            ("C", "Trade (% of GDP)"),
        ];
        let names = names
            .map(|(code, name)| (code.to_owned(), name.to_owned()))
            .into();
        assert_eq!(matching(&names, "gdp growth")[0].0, "B");
        assert_eq!(matching(&names, "GDP by country").len(), 3);
        assert_eq!(kind("GDP growth (annual %)"), Kind::Percent);
        assert_eq!(kind("Population, total"), Kind::Number);
    }
}
