//! Plain, located explanations for options in agent requests.

use serde_json::{Map, Value as Json, json};

fn choices(values: &[Json]) -> String {
    values
        .iter()
        .map(|v| {
            v.as_str()
                .map_or_else(|| v.to_string(), |s| format!("“{s}”"))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn fits(value: &Json, schema: &Json) -> bool {
    let kind = schema["type"].as_str().or_else(|| {
        schema["enum"]
            .as_array()
            .and_then(|v| v.first())
            .and_then(|v| v.as_str().map(|_| "string"))
    });
    match kind {
        Some("string") => value.is_string(),
        Some("array") => value.is_array(),
        Some("object") => value.is_object(),
        Some("boolean") => value.is_boolean(),
        Some("number") => value.is_number(),
        Some("integer") => value.is_i64() || value.is_u64(),
        _ => true,
    }
}

fn check(value: &Json, schema: &Json, path: &str) -> Result<(), String> {
    if let Some(options) = schema["oneOf"].as_array() {
        if value.is_object()
            && options.iter().all(|s| s["properties"].is_object())
            && !options.iter().any(|s| {
                s["required"]
                    .as_array()
                    .is_some_and(|r| r.iter().any(|k| value.get(k.as_str().unwrap()).is_some()))
            })
        {
            let names: Vec<_> = options
                .iter()
                .flat_map(|s| s["properties"].as_object().unwrap().keys())
                .map(|s| json!(s))
                .collect();
            return Err(format!("For {path}, choose one of {}.", choices(&names)));
        }
        let option = options
            .iter()
            .find(|s| {
                fits(value, s)
                    && s["required"]
                        .as_array()
                        .is_none_or(|r| r.iter().any(|k| value.get(k.as_str().unwrap()).is_some()))
            })
            .or_else(|| options.iter().find(|s| fits(value, s)))
            .unwrap_or(&options[0]);
        return check(value, option, path);
    }
    if !fits(value, schema) {
        let kind = match schema["type"].as_str().unwrap_or("string") {
            "array" => "a list",
            "object" => "named fields",
            "boolean" => "true or false",
            "integer" => "a whole number",
            "number" => "a number",
            _ => "text",
        };
        return Err(format!("For {path}, use {kind}."));
    }
    if let Some(allowed) = schema["enum"].as_array()
        && !allowed.contains(value)
    {
        return Err(format!("For {path}, choose {}.", choices(allowed)));
    }
    if let Some(n) = value.as_f64() {
        for (key, words, inclusive) in [
            ("minimum", "at least", true),
            ("exclusiveMinimum", "greater than", false),
        ] {
            let bad = schema[key]
                .as_f64()
                .is_some_and(|bound| if inclusive { n < bound } else { n <= bound });
            if bad {
                let bound = if schema[key].as_f64() == Some(0.0) {
                    "zero".into()
                } else {
                    schema[key].to_string()
                };
                return Err(format!("For {path}, use a number {words} {bound}."));
            }
        }
    }
    if let Some(values) = value.as_array() {
        if schema["minItems"]
            .as_u64()
            .is_some_and(|n| values.len() < n as usize)
            || schema["maxItems"]
                .as_u64()
                .is_some_and(|n| values.len() > n as usize)
        {
            return Err(format!(
                "For {path}, use {} to {} items.",
                schema["minItems"], schema["maxItems"]
            ));
        }
        for (i, value) in values.iter().enumerate() {
            let item = schema["prefixItems"].get(i).unwrap_or(&schema["items"]);
            check(value, item, &format!("{path}[{i}]"))?;
        }
    }
    if let Some(values) = value.as_object() {
        if let Some(required) = schema["required"].as_array() {
            for key in required.iter().filter_map(Json::as_str) {
                if !values.contains_key(key) {
                    return Err(format!("Give {path}.{key}."));
                }
            }
        }
        for (key, value) in values {
            let at = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            if let Some(properties) = schema["properties"].as_object() {
                let field = properties.get(key).ok_or_else(|| {
                    format!(
                        "Unknown field “{at}”. Choose from {}.",
                        properties.keys().cloned().collect::<Vec<_>>().join(", ")
                    )
                })?;
                check(value, field, &at)?;
            } else if schema["additionalProperties"].is_object() {
                check(value, &schema["additionalProperties"], &at)?;
            }
        }
    }
    Ok(())
}

/// The same with choices such as “yellow” in the case that the tool has them in.
pub(super) fn spelled(mut args: Json, fields: &Map<String, Json>) -> Json {
    for (key, value) in args.as_object_mut().into_iter().flatten() {
        let choices = fields.get(key).and_then(|field| field["enum"].as_array());
        let same = |choice: &&Json| {
            let pair = choice.as_str().zip(value.as_str());
            pair.is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        };
        if let Some(choice) = choices.into_iter().flatten().find(same) {
            *value = choice.clone();
        }
    }
    args
}

pub(super) fn pivot(args: &Json, spec: &Json) -> Result<(), String> {
    let mut spec = spec.clone();
    let values = json!({"type":"array","items":{"type":"string"}});
    let tests = super::super::rules::Test::ALL.map(|(test, _)| test);
    spec["properties"]["filter"]["additionalProperties"] = json!({"oneOf":[
        {"type":"object","properties":{"Values":values},"required":["Values"]},
        {"type":"object","properties":{"Without":values},"required":["Without"]},
        {"type":"object","properties":{"Rule":{"type":"array","minItems":2,"maxItems":2,
            "prefixItems":[{"enum":tests},values]}},"required":["Rule"]}
    ]});
    check(args, &spec, "")
}

pub(super) fn color(name: &str, field: &str, values: &[Json]) -> String {
    let a: Vec<_> = name.to_lowercase().chars().collect();
    let mut ranked: Vec<_> = values
        .iter()
        .filter_map(Json::as_str)
        .map(|s| {
            let mut row: Vec<_> = (0..=a.len()).collect();
            for (i, c) in s.to_lowercase().chars().enumerate() {
                let mut diagonal = row[0];
                row[0] = i + 1;
                for j in 0..a.len() {
                    let old = row[j + 1];
                    row[j + 1] = (row[j] + 1)
                        .min(old + 1)
                        .min(diagonal + usize::from(c != a[j]));
                    diagonal = old;
                }
            }
            (row[a.len()], s)
        })
        .collect();
    ranked.sort_by_key(|(distance, name)| (*distance, name.len(), *name));
    let near: Vec<_> = ranked
        .into_iter()
        .take(3)
        .map(|(_, name)| json!(name))
        .collect();
    format!("Unknown {field} color “{name}”. Try {}.", choices(&near))
}
