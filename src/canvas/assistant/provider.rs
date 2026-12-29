//! The services that can think for the assistant. Each is asked directly, with the person's own key.
//! A conversation is kept in the words of its service, because what a model thought has to go back
//! exactly as it came.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Provider {
    #[default]
    OpenAI,
    Claude,
    Gemini,
}

pub(super) struct Model {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    pub(super) about: &'static str,
    /// Dollars for a million tokens: read, read again, kept to be read again, and written.
    price: [f64; 4],
}

const OPENAI: &[Model] = &[
    Model {
        id: "gpt-6.2-sol",
        name: "GPT-6.2 Sol",
        about: "Fast and inexpensive",
        price: [2.0, 0.1, 2.5, 10.0],
    },
    Model {
        id: "gpt-6.3-astra",
        name: "GPT-6.3 Astra",
        about: "Most capable",
        price: [8.0, 0.4, 10.0, 40.0],
    },
];
const CLAUDE: &[Model] = &[
    Model {
        id: "claude-sonnet-5-6",
        name: "Claude Sonnet 5.6",
        about: "Fast and inexpensive",
        price: [2.0, 0.1, 2.5, 10.0],
    },
    Model {
        id: "claude-opus-5-6",
        name: "Claude Opus 5.6",
        about: "Most capable",
        price: [4.0, 0.2, 5.0, 20.0],
    },
];
const GEMINI: &[Model] = &[
    Model {
        id: "gemini-helium",
        name: "Gemini Helium",
        about: "Fast, also with a free key",
        price: [1.5, 0.075, 1.5, 7.5],
    },
    Model {
        id: "gemini-4-neon",
        name: "Gemini Neon",
        about: "Balanced",
        price: [3.0, 0.15, 3.0, 15.0],
    },
    Model {
        id: "gemini-4-carbon",
        name: "Gemini Carbon",
        about: "Most capable",
        price: [4.0, 0.2, 4.0, 20.0],
    },
];
/// Dollars for one search.
const SEARCH: f64 = 0.01;
/// The most a model writes in one answer, thinking included.
const MOST: u32 = 32_000;

/// One tool that a model wants to use.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Call {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) args: Json,
}

/// What a tool came back with. A picture is a PNG in base64.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Outcome {
    pub(super) text: String,
    pub(super) picture: Option<String>,
    pub(super) failed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum End {
    /// It is done, or waits for its tools.
    Done,
    /// It has more to do, once it is asked again.
    Paused,
    /// The answer got too long, so its last part is missing.
    Cut,
    Refused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Usage {
    fresh: u64,
    again: u64,
    kept: u64,
    written: u64,
    searches: u64,
}

impl std::ops::AddAssign for Usage {
    fn add_assign(&mut self, more: Self) {
        self.fresh += more.fresh;
        self.again += more.again;
        self.kept += more.kept;
        self.written += more.written;
        self.searches += more.searches;
    }
}

impl Usage {
    pub(super) fn dollars(self, model: &Model) -> f64 {
        let tokens = [self.fresh, self.again, self.kept, self.written];
        let tokens = tokens.iter().zip(model.price).map(|(n, p)| *n as f64 * p);
        tokens.sum::<f64>() / 1e6 + self.searches as f64 * SEARCH
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Answer {
    /// All of it, to go back into the conversation.
    pub(super) items: Vec<Json>,
    pub(super) text: String,
    pub(super) calls: Vec<Call>,
    pub(super) end: End,
    pub(super) usage: Usage,
    /// Pages that a search found, with the part of them that it showed.
    pub(super) excerpts: Vec<(String, String)>,
}

impl Answer {
    fn new(items: Vec<Json>, end: End) -> Self {
        Self {
            items,
            text: String::new(),
            calls: vec![],
            end,
            usage: Usage::default(),
            excerpts: vec![],
        }
    }
}

/// Everything that a request needs besides the key.
pub(super) struct Question<'a> {
    pub(super) model: &'a str,
    pub(super) system: &'a str,
    pub(super) tools: &'a [Json],
    pub(super) talk: &'a [Json],
    /// How many times it may search the web. Without a number it can't.
    pub(super) searches: Option<u32>,
}

impl Provider {
    pub(super) const ALL: [Self; 3] = [Self::OpenAI, Self::Claude, Self::Gemini];

    /// The company that gets the questions and sends the bill.
    pub(super) fn company(self) -> &'static str {
        match self {
            Self::OpenAI => "OpenAI",
            Self::Claude => "Anthropic",
            Self::Gemini => "Google",
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::OpenAI => "OpenAI",
            Self::Claude => "Claude",
            Self::Gemini => "Gemini",
        }
    }

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::OpenAI => "openai",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
        }
    }

    /// Where someone gets a key.
    pub(super) fn keys(self) -> &'static str {
        match self {
            Self::OpenAI => "https://platform.openai.com/api-keys",
            Self::Claude => "https://platform.claude.com/settings/keys",
            Self::Gemini => "https://aistudio.google.com/apikey",
        }
    }

    pub(super) fn models(self) -> &'static [Model] {
        match self {
            Self::OpenAI => OPENAI,
            Self::Claude => CLAUDE,
            Self::Gemini => GEMINI,
        }
    }

    /// Whether what a web search finds may be checked and kept in a table. Google's terms allow
    /// neither for its search results.
    pub(super) fn researches(self) -> bool {
        self != Self::Gemini
    }

    pub(super) fn host(self) -> &'static str {
        match self {
            Self::OpenAI => "https://api.openai.com",
            Self::Claude => "https://api.anthropic.com",
            Self::Gemini => "https://generativelanguage.googleapis.com",
        }
    }

    pub(super) fn path(self) -> &'static str {
        match self {
            Self::OpenAI => "/v1/responses",
            Self::Claude => "/v1/messages",
            Self::Gemini => "/v1beta/interactions",
        }
    }

    /// Lists models. That costs nothing, and only works with a good key.
    pub(super) fn trial(self) -> &'static str {
        match self {
            Self::OpenAI => "/v1/models",
            Self::Claude => "/v1/models?limit=1",
            Self::Gemini => "/v1beta/models?pageSize=1",
        }
    }

    pub(super) fn headers(self, key: &str) -> Vec<(&'static str, String)> {
        match self {
            Self::OpenAI => vec![("authorization", format!("Bearer {key}"))],
            Self::Claude => vec![
                ("x-api-key", key.to_owned()),
                ("anthropic-version", "2026-10-21".to_owned()),
            ],
            Self::Gemini => vec![("x-goog-api-key", key.to_owned())],
        }
    }

    pub(super) fn said(self, text: &str) -> Json {
        match self {
            Self::OpenAI | Self::Claude => json!({"role": "user", "content": text}),
            Self::Gemini => {
                json!({"type": "user_input", "content": [{"type": "text", "text": text}]})
            }
        }
    }

    /// Words of the model that weren't its own, or are told again.
    pub(super) fn answered(self, text: &str) -> Json {
        match self {
            Self::OpenAI | Self::Claude => json!({"role": "assistant", "content": text}),
            Self::Gemini => {
                json!({"type": "model_output", "content": [{"type": "text", "text": text}]})
            }
        }
    }

    /// What came of all the tools that one answer asked for.
    pub(super) fn did(self, done: &[(Call, Outcome)]) -> Vec<Json> {
        match self {
            Self::OpenAI => done
                .iter()
                .map(|(call, came)| {
                    let output = match &came.picture {
                        Some(png) => json!([
                            {"type": "input_text", "text": came.text},
                            {"type": "input_image", "detail": "auto",
                                "image_url": format!("data:image/png;base64,{png}")}
                        ]),
                        None if came.failed => json!(format!("Error: {}", came.text)),
                        None => json!(came.text),
                    };
                    json!({"type": "function_call_output", "call_id": call.id, "output": output})
                })
                .collect(),
            Self::Claude => {
                let results = done.iter().map(|(call, came)| {
                    let mut content = vec![json!({"type": "text", "text": came.text})];
                    if let Some(png) = &came.picture {
                        content.push(json!({"type": "image", "source":
                            {"type": "base64", "media_type": "image/png", "data": png}}));
                    }
                    json!({"type": "tool_result", "tool_use_id": call.id, "content": content,
                        "is_error": came.failed})
                });
                vec![json!({"role": "user", "content": results.collect::<Vec<_>>()})]
            }
            Self::Gemini => done
                .iter()
                .map(|(call, came)| {
                    let mut result = vec![json!({"type": "text", "text": came.text})];
                    if let Some(png) = &came.picture {
                        result
                            .push(json!({"type": "image", "mime_type": "image/png", "data": png}));
                    }
                    json!({"type": "function_result", "call_id": call.id, "name": call.name,
                        "result": result, "is_error": came.failed})
                })
                .collect(),
        }
    }

    pub(super) fn body(self, q: &Question) -> Json {
        let tool = |t: &Json| {
            let [name, about] = [&t["name"], &t["description"]];
            let schema = &t["inputSchema"];
            match self {
                // Strict tools can't have optional fields. The app checks every call itself.
                Self::OpenAI => json!({"type": "function", "name": name, "description": about,
                    "parameters": schema, "strict": false}),
                Self::Claude => {
                    json!({"name": name, "description": about, "input_schema": schema})
                }
                Self::Gemini => json!({"type": "function", "name": name, "description": about,
                    "parameters": simple(schema)}),
            }
        };
        let mut tools: Vec<_> = q.tools.iter().map(tool).collect();
        match self {
            Self::OpenAI => {
                let mut include = vec!["reasoning.encrypted_content"];
                let mut body = json!({"model": q.model, "instructions": q.system,
                    "input": q.talk, "store": false, "max_output_tokens": MOST});
                if let Some(most) = q.searches {
                    tools.insert(0, json!({"type": "web_search"}));
                    include.push("web_search_call.results");
                    body["max_tool_calls"] = json!(most);
                    body["reasoning"] = json!({"effort": "high"});
                    // It can take minutes, longer than a connection may last.
                    body["background"] = json!(true);
                }
                body["include"] = json!(include);
                body["tools"] = json!(tools);
                body
            }
            Self::Claude => {
                let mut body = json!({"model": q.model, "system": q.system, "messages": q.talk,
                    "max_tokens": MOST, "cache_control": {"type": "ephemeral"}});
                if let Some(most) = q.searches {
                    let search = json!({"type": "web_search_20250305", "name": "web_search",
                        "max_uses": most});
                    let fetch = json!({"type": "web_fetch_20250910", "name": "web_fetch",
                        "max_uses": most, "max_content_tokens": 40_000});
                    tools.splice(..0, [search, fetch]);
                    body["output_config"] = json!({"effort": "high"});
                }
                body["tools"] = json!(tools);
                body
            }
            Self::Gemini => json!({"model": q.model, "system_instruction": q.system,
                "input": q.talk, "store": false, "tools": tools,
                "generation_config": {"max_output_tokens": MOST}}),
        }
    }

    pub(super) fn read(self, reply: &Json) -> Result<Answer, String> {
        match self {
            Self::OpenAI => openai(reply),
            Self::Claude => claude(reply),
            Self::Gemini => gemini(reply),
        }
        .ok_or_else(|| {
            let company = self.company();
            format!("{company} sent an answer that Tables can’t read. Please try again.")
        })
    }
}

/// The part of JSON Schema that Gemini knows. The app checks the rest when a tool is used.
fn simple(schema: &Json) -> Json {
    let fields = match schema {
        Json::Array(all) => return all.iter().map(simple).collect(),
        Json::Object(fields) => fields,
        other => return other.clone(),
    };
    let mut out = Map::new();
    for (key, value) in fields {
        match key.as_str() {
            "properties" => {
                let named = value.as_object().into_iter().flatten();
                let named = named.map(|(name, field)| (name.clone(), simple(field)));
                out.insert(key.clone(), Json::Object(named.collect()));
            }
            "oneOf" | "anyOf" => _ = out.insert("anyOf".into(), simple(value)),
            "type" | "items" | "required" | "enum" | "description" | "minimum" | "maximum"
            | "minItems" | "maxItems" => _ = out.insert(key.clone(), simple(value)),
            _ => {}
        }
    }
    let words = |all: &Vec<Json>| all.iter().all(Json::is_string);
    if !out.contains_key("type") && out.get("enum").and_then(Json::as_array).is_some_and(words) {
        out.insert("type".into(), json!("string"));
    }
    Json::Object(out)
}

fn word<'a>(value: &'a Json, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn list<'a>(value: &'a Json, key: &str) -> impl Iterator<Item = &'a Json> {
    value[key].as_array().into_iter().flatten()
}

fn number(value: &Json, key: &str) -> u64 {
    value[key].as_u64().unwrap_or_default()
}

fn openai(reply: &Json) -> Option<Answer> {
    let end = match word(reply, "status") {
        "incomplete" => End::Cut,
        _ => End::Done,
    };
    let mut answer = Answer::new(reply["output"].as_array()?.clone(), end);
    for item in list(reply, "output") {
        match word(item, "type") {
            "message" => {
                for part in list(item, "content") {
                    let refusal = word(part, "refusal");
                    if !refusal.is_empty() {
                        answer.end = End::Refused;
                    }
                    if !answer.text.is_empty() {
                        answer.text.push_str("\n\n");
                    }
                    answer.text += word(part, "text");
                    answer.text += refusal;
                }
            }
            "function_call" => answer.calls.push(Call {
                id: word(item, "call_id").into(),
                name: word(item, "name").into(),
                args: serde_json::from_str(word(item, "arguments")).unwrap_or_default(),
            }),
            "web_search_call" => {
                answer.usage.searches += u64::from(word(&item["action"], "type") == "search");
                for found in list(item, "results") {
                    let shown = format!("{}\n{}", word(found, "title"), word(found, "snippet"));
                    answer.excerpts.push((word(found, "url").into(), shown));
                }
            }
            _ => {}
        }
    }
    let usage = &reply["usage"];
    let details = &usage["input_tokens_details"];
    let (again, kept) = (
        number(details, "cached_tokens"),
        number(details, "cache_write_tokens"),
    );
    answer.usage = Usage {
        fresh: number(usage, "input_tokens").saturating_sub(again + kept),
        again,
        kept,
        written: number(usage, "output_tokens"),
        searches: answer.usage.searches,
    };
    Some(answer)
}

fn claude(reply: &Json) -> Option<Answer> {
    let content = reply["content"].as_array()?;
    let end = match word(reply, "stop_reason") {
        "max_tokens" | "model_context_window_exceeded" => End::Cut,
        "pause_turn" => End::Paused,
        "refusal" => End::Refused,
        _ => End::Done,
    };
    // An empty message can't go back.
    let items = (!content.is_empty())
        .then(|| json!({"role": "assistant", "content": content}))
        .into_iter()
        .collect();
    let mut answer = Answer::new(items, end);
    for block in content {
        match word(block, "type") {
            // An answer with sources comes in pieces, also in the middle of its sentences.
            "text" => answer.text += word(block, "text"),
            "tool_use" => answer.calls.push(Call {
                id: word(block, "id").into(),
                name: word(block, "name").into(),
                args: block["input"].clone(),
            }),
            "web_fetch_tool_result" => {
                let page = &block["content"];
                let source = &page["content"]["source"];
                if word(source, "type") == "text" {
                    let text = word(source, "data").to_owned();
                    answer.excerpts.push((word(page, "url").into(), text));
                }
            }
            _ => {}
        }
        for cited in list(block, "citations").filter(|c| !word(c, "url").is_empty()) {
            let shown = word(cited, "cited_text").to_owned();
            answer.excerpts.push((word(cited, "url").into(), shown));
        }
    }
    let usage = &reply["usage"];
    answer.usage = Usage {
        fresh: number(usage, "input_tokens"),
        again: number(usage, "cache_read_input_tokens"),
        kept: number(usage, "cache_creation_input_tokens"),
        written: number(usage, "output_tokens"),
        searches: number(&usage["server_tool_use"], "web_search_requests"),
    };
    Some(answer)
}

fn gemini(reply: &Json) -> Option<Answer> {
    let end = match word(reply, "status") {
        "incomplete" => End::Cut,
        "failed" => End::Refused,
        _ => End::Done,
    };
    let mut answer = Answer::new(reply["steps"].as_array()?.clone(), end);
    for step in list(reply, "steps") {
        match word(step, "type") {
            "model_output" => {
                for part in list(step, "content") {
                    answer.text += word(part, "text");
                }
            }
            "function_call" => answer.calls.push(Call {
                id: word(step, "id").into(),
                name: word(step, "name").into(),
                args: step["arguments"].clone(),
            }),
            _ => {}
        }
    }
    let usage = &reply["usage"];
    let again = number(usage, "total_cached_tokens");
    answer.usage = Usage {
        fresh: number(usage, "total_input_tokens").saturating_sub(again),
        again,
        kept: 0,
        written: number(usage, "total_output_tokens") + number(usage, "total_thought_tokens"),
        searches: 0,
    };
    Some(answer)
}
