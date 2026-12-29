use super::*;
use std::sync::LazyLock;

/// The guide in the README, one entry for each paragraph and each point of a list.
static GUIDE: LazyLock<Vec<(&str, &str)>> = LazyLock::new(|| {
    let text = include_str!("../../README.md");
    let text = text
        .split_once("## Using Canvas")
        .map_or(text, |(_, guide)| guide);
    let mut heading = "Using Canvas";
    let mut out = vec![];
    for part in text.split("\n\n").flat_map(|part| part.split("\n- ")) {
        let part = part.trim().trim_start_matches("- ");
        match part.strip_prefix('#') {
            Some(title) => {
                heading = title
                    .trim_start_matches('#')
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim()
            }
            None if part.starts_with("```") || part.is_empty() => {}
            None => out.push((heading, part)),
        }
    }
    out
});

pub(super) fn tool() -> Json {
    mcp::tool(
        "app_help",
        "Look up how something is done in Tables Canvas: its menu commands with their shortcuts, \
         and the parts of the guide about it. Use it for every question about the app, because it \
         isn’t the same as Numbers or Excel.",
        true,
        &["question"],
        json!({"question": {"type": "string", "description": "The topic in a few English words, such as “freeze header row” or “export to Excel”."}}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    question: String,
}

fn stem(word: &str) -> String {
    let word = word.to_lowercase();
    let short = ["ing", "es", "s", "e"]
        .iter()
        .find_map(|end| word.strip_suffix(end));
    short.filter(|w| w.len() > 2).unwrap_or(&word).to_owned()
}

/// How well a text fits: rare words count for more.
fn fit(text: &str, wanted: &[(String, f64)]) -> f64 {
    let text = text.to_lowercase();
    let hits = wanted
        .iter()
        .filter(|(word, _)| text.contains(word.as_str()));
    hits.map(|(_, weight)| weight).sum()
}

pub(super) fn find(a: Args) -> Reply {
    let common = [
        "how", "do", "can", "the", "to", "in", "my", "of", "is", "are", "what", "where", "with",
        "and", "for", "it", "an", "on", "does", "you", "this", "that", "app", "tables", "canvas",
    ];
    let words = a.question.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|w| w.len() > 1 && !common.contains(&w.to_lowercase().as_str()));
    let wanted: Vec<(String, f64)> = words
        .map(|word| {
            let word = stem(word);
            let found = GUIDE
                .iter()
                .filter(|(_, part)| part.to_lowercase().contains(&word));
            let weight = (GUIDE.len() as f64 / (1.0 + found.count() as f64))
                .ln()
                .max(0.1);
            (word, weight)
        })
        .collect();
    if wanted.is_empty() {
        return Err("Say what the question is about, in a few English words.".into());
    }
    let mut commands: Vec<_> = crate::canvas::menus::listed()
        .into_iter()
        .map(|(path, keys)| (fit(&path, &wanted), path, keys))
        .filter(|(fit, ..)| *fit > 0.0)
        .collect();
    commands.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.len().cmp(&b.1.len())));
    let mut guide: Vec<_> = GUIDE
        .iter()
        .map(|(heading, part)| {
            (
                fit(part, &wanted) + 0.5 * fit(heading, &wanted),
                heading,
                part,
            )
        })
        .filter(|(fit, ..)| *fit > 0.0)
        .collect();
    guide.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.2.len().cmp(&b.2.len())));
    // What only shares a common word with the question would mislead.
    let best = commands.first().map_or(0.0, |c| c.0);
    commands.retain(|c| c.0 > 0.6 * best);
    let best = guide.first().map_or(0.0, |g| g.0);
    guide.retain(|g| g.0 > 0.5 * best);
    if commands.is_empty() && guide.is_empty() {
        return Err(
            "The guide says nothing about this. Say that you don’t know, or try other words."
                .into(),
        );
    }
    let commands = commands.iter().take(8).map(|(_, path, keys)| {
        let keys = if keys.is_empty() { "none" } else { keys };
        json!({"command": path, "shortcut": keys})
    });
    let guide = guide
        .iter()
        .take(5)
        .map(|(_, heading, part)| json!({"about": heading, "text": part}));
    Ok(
        json!({"commands": commands.collect::<Vec<_>>(), "guide": guide.collect::<Vec<_>>(),
        "remark": "Commands act on what is selected: click a table’s title, a heading or cells first."}),
    )
}
