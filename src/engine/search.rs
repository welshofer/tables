//! Case-insensitive wildcard searches keep positions in the original text.

enum Part {
    Star,
    One,
    Text([String; 2]),
}

struct Folded {
    text: String,
    breaks: Vec<usize>,
    upper: bool,
}

fn uppercase_char(c: char) -> impl Iterator<Item = char> {
    // Uppercasing expands ß, but not its capital form.
    (if c == 'ẞ' { 'ß' } else { c }).to_uppercase()
}

impl Folded {
    fn new(chars: &[char], upper: bool) -> Self {
        let text = chars.iter().collect::<String>();
        let text = if upper {
            text.chars().flat_map(uppercase_char).collect()
        } else {
            text.to_lowercase()
        };
        let mut breaks = vec![0];
        for c in chars {
            let bytes = if upper {
                uppercase_char(*c).map(char::len_utf8).sum::<usize>()
            } else {
                c.to_lowercase().map(char::len_utf8).sum::<usize>()
            };
            breaks.push(breaks.last().unwrap() + bytes);
        }
        Self {
            text,
            breaks,
            upper,
        }
    }

    fn at(&self, start: usize, part: &str) -> Option<usize> {
        let begin = *self.breaks.get(start)?;
        if !self.text[begin..].starts_with(part) {
            return None;
        }
        let end = begin + part.len();
        if self.upper {
            self.breaks.binary_search(&end).ok()
        } else {
            // A lowercase match can end within İ; the next wildcard still skips one original char.
            Some(self.breaks.partition_point(|b| *b < end))
        }
    }

    fn first(&self, part: &str) -> Option<usize> {
        let mut from = 0;
        while let Some(offset) = self.text[from..].find(part) {
            let at = from + offset;
            let end = at + part.len();
            let begin = if self.upper {
                self.breaks.binary_search(&at).ok()
            } else {
                Some(self.breaks.partition_point(|b| *b <= at) - 1)
            };
            if let Some(begin) = begin
                && (!self.upper || self.breaks.binary_search(&end).is_ok())
            {
                return Some(begin);
            }
            // An invalid expansion can overlap the next valid match.
            from = at + self.text[at..].chars().next()?.len_utf8();
        }
        None
    }
}

fn parts(pattern: &[(char, bool)]) -> Vec<Part> {
    let mut parts = vec![];
    let mut text = String::new();
    let flush = |parts: &mut Vec<Part>, text: &mut String| {
        if !text.is_empty() {
            parts.push(Part::Text([
                text.to_lowercase(),
                text.chars().flat_map(uppercase_char).collect(),
            ]));
            text.clear();
        }
    };
    for &(c, literal) in pattern {
        if literal {
            text.push(c);
        } else {
            flush(&mut parts, &mut text);
            parts.push(if c == '*' { Part::Star } else { Part::One });
        }
    }
    flush(&mut parts, &mut text);
    parts
}

pub(super) fn find(pattern: &[(char, bool)], text: &[char]) -> Option<usize> {
    let parts = parts(pattern);
    if parts.is_empty() {
        return Some(0);
    }
    let lower = Folded::new(text, false);
    let upper = Folded::new(text, true);
    if let [Part::Text(words)] = parts.as_slice() {
        return [lower.first(&words[0]), upper.first(&words[1])]
            .into_iter()
            .flatten()
            .min();
    }
    let (mut first, mut i, mut j) = (0, 0, 0);
    let mut star = None;
    while j < text.len() {
        if i == parts.len() {
            return Some(first);
        }
        let next = match &parts[i] {
            Part::Star => {
                star = Some((i, j));
                i += 1;
                continue;
            }
            Part::One => Some(j + 1),
            Part::Text(words) => lower.at(j, &words[0]).or_else(|| upper.at(j, &words[1])),
        };
        if let Some(next) = next {
            i += 1;
            j = next;
        } else if let Some((si, sj)) = star {
            i = si + 1;
            j = sj + 1;
            star = Some((si, sj + 1));
        } else {
            first += 1;
            j = first;
            i = 0;
        }
    }
    parts[i..]
        .iter()
        .all(|p| matches!(p, Part::Star))
        .then_some(first)
}
