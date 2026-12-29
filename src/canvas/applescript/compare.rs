//! Tests such as “every row whose value of cell 1 contains "Online"”.

use super::finder::{Finder, Found, Thing};
use super::{Failure, Result, word};
use serde_json::Value as Json;
use std::cmp::Ordering;

impl Finder<'_> {
    pub(super) fn passes(&self, test: &Json, it: Thing) -> Result<bool> {
        if let Some(test) = test.get("logi") {
            let terms = test["term"].as_array().map_or(&[][..], Vec::as_slice);
            let each = terms.iter().map(|term| self.passes(term, it));
            let each = each.collect::<Result<Vec<_>>>()?;
            return Ok(match word(&test["logc"]) {
                "NOT " => !each.contains(&true),
                "OR  " => each.contains(&true),
                _ => !each.contains(&false),
            });
        }
        let Some(test) = test.get("cmpd") else {
            return Err(Failure::missing("That isn’t a comparison."));
        };
        let a = self.find(&test["obj1"], Some(it))?;
        let b = self.find(&test["obj2"], Some(it))?;
        let order = || self.order(&a, &b);
        Ok(match word(&test["relo"]) {
            "=   " => self.same(&a, &b),
            ">   " => order().is_some_and(Ordering::is_gt),
            ">=  " => order().is_some_and(Ordering::is_ge),
            "<   " => order().is_some_and(Ordering::is_lt),
            "<=  " => order().is_some_and(Ordering::is_le),
            "cont" => match &a {
                Found::List(all) => all.iter().any(|item| self.same(item, &b)),
                _ => self.texts(&a, &b).is_some_and(|[a, b]| a.contains(&b)),
            },
            "bgwt" => self.texts(&a, &b).is_some_and(|[a, b]| a.starts_with(&b)),
            "ends" => self.texts(&a, &b).is_some_and(|[a, b]| a.ends_with(&b)),
            _ => return Err(Failure::missing("That comparison isn’t known here.")),
        })
    }

    fn same(&self, a: &Found, b: &Found) -> bool {
        // “number” and “text” are formats of cells here and classes for AppleScript.
        let words = |a, b| !word(a).is_empty() && word(a) == word(b);
        a == b
            || matches!((a, b), (Found::Data(a), Found::Data(b)) if words(a, b))
            || self.order(a, b) == Some(Ordering::Equal)
    }

    /// Two numbers, two texts or two dates have an order. Nothing else does.
    fn order(&self, a: &Found, b: &Found) -> Option<Ordering> {
        if let Some([a, b]) = self.texts(a, b) {
            return Some(a.cmp(&b));
        }
        let (Found::Data(a), Found::Data(b)) = (a, b) else {
            return None;
        };
        let (a, b) = match (a.get("ldt "), b.get("ldt ")) {
            (Some(a), Some(b)) => (a, b),
            _ => (a, b),
        };
        a.as_f64()?.partial_cmp(&b.as_f64()?)
    }

    fn texts(&self, a: &Found, b: &Found) -> Option<[String; 2]> {
        let (Found::Data(Json::String(a)), Found::Data(Json::String(b))) = (a, b) else {
            return None;
        };
        Some(match self.case {
            true => [a.clone(), b.clone()],
            false => [a.to_lowercase(), b.to_lowercase()],
        })
    }
}
