//! Small, bounded XML trees for workbook parts. No DTDs or external entities.

use std::collections::BTreeMap;

type Read<T> = Result<T, &'static str>;
const BAD: &str = "The workbook has damaged XML.";
const LIMIT: &str = "The workbook XML is too large or deeply nested.";

#[derive(Default, Debug, Clone)]
pub(super) struct Element {
    pub name: String,
    pub attrs: BTreeMap<String, String>,
    pub children: Vec<Element>,
    content: String,
}

impl Element {
    pub fn attrs_only(&self) -> Self {
        Self {
            name: self.name.clone(),
            attrs: self.attrs.clone(),
            ..Default::default()
        }
    }

    pub fn named(&self, name: &str) -> bool {
        self.name.rsplit(':').next() == Some(name)
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.get(name).map(String::as_str)
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Self> {
        self.children.iter().filter(move |e| e.named(name))
    }

    pub fn first(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|e| e.named(name))
    }

    pub fn text(&self) -> String {
        let mut text = self.content.clone();
        for child in &self.children {
            text.push_str(&child.text());
        }
        text
    }
}

fn character(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' |
        '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

fn decoded(raw: &str) -> Read<String> {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let end = rest.find(';').ok_or(BAD)?;
        let entity = &rest[..end];
        let c = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let value = if let Some(hex) = entity.strip_prefix("#x") {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    entity.strip_prefix('#').and_then(|n| n.parse().ok())
                };
                value.and_then(char::from_u32).ok_or(BAD)?
            }
        };
        if !character(c) {
            return Err(BAD);
        }
        out.push(c);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

struct Parser<'a> {
    rest: &'a str,
}

impl<'a> Parser<'a> {
    fn spaces(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
    }

    fn name(&mut self) -> Read<&'a str> {
        let first = self.rest.bytes().next().ok_or(BAD)?;
        if !first.is_ascii_alphabetic() && !b"_:".contains(&first) {
            return Err(BAD);
        }
        let end = self
            .rest
            .find(|c: char| !c.is_ascii_alphanumeric() && !"_:.-".contains(c))
            .unwrap_or(self.rest.len());
        let name = &self.rest[..end];
        self.rest = &self.rest[end..];
        Ok(name)
    }

    fn until(&mut self, end: &str) -> Read<&'a str> {
        let at = self.rest.find(end).ok_or(BAD)?;
        let part = &self.rest[..at];
        self.rest = &self.rest[at + end.len()..];
        Ok(part)
    }
}

pub(super) fn read(bytes: &[u8]) -> Read<Element> {
    if bytes.len() > 16 << 20 {
        return Err(LIMIT);
    }
    let utf16;
    let text = if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
        if bytes.len() % 2 != 0 {
            return Err(BAD);
        }
        let little = bytes[0] == 255;
        let words = bytes[2..].chunks_exact(2).map(|b| {
            if little {
                u16::from_le_bytes([b[0], b[1]])
            } else {
                u16::from_be_bytes([b[0], b[1]])
            }
        });
        utf16 = String::from_utf16(&words.collect::<Vec<_>>()).map_err(|_| BAD)?;
        &utf16
    } else {
        std::str::from_utf8(bytes).map_err(|_| BAD)?
    };
    if text.len() > 16 << 20 {
        return Err(LIMIT);
    }
    if !text.chars().all(character) {
        return Err(BAD);
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = normalized.as_str();
    let mut p = Parser {
        rest: text.strip_prefix('\u{feff}').unwrap_or(text),
    };
    let mut stack = vec![Element::default()];
    let mut count = 0;
    while !p.rest.is_empty() {
        count += 1;
        if count % 4096 == 0 {
            super::opening::check()?;
        }
        if count > 1_000_000 || stack.len() > 64 {
            return Err(LIMIT);
        }
        if let Some(rest) = p.rest.strip_prefix("<!--") {
            p.rest = rest;
            if p.until("-->")?.contains("--") {
                return Err(BAD);
            }
        } else if let Some(rest) = p.rest.strip_prefix("<?") {
            p.rest = rest;
            p.until("?>")?;
        } else if let Some(rest) = p.rest.strip_prefix("</") {
            p.rest = rest;
            let name = p.name()?;
            p.spaces();
            p.rest = p.rest.strip_prefix('>').ok_or(BAD)?;
            let node = stack.pop().ok_or(BAD)?;
            if node.name != name || stack.is_empty() {
                return Err(BAD);
            }
            stack.last_mut().ok_or(BAD)?.children.push(node);
        } else if let Some(rest) = p.rest.strip_prefix("<![CDATA[") {
            p.rest = rest;
            let content = p.until("]]>")?.to_owned();
            if stack.len() == 1 {
                return Err(BAD);
            }
            stack.last_mut().ok_or(BAD)?.children.push(Element {
                content,
                ..Default::default()
            });
        } else if let Some(rest) = p.rest.strip_prefix('<') {
            p.rest = rest;
            let mut node = Element {
                name: p.name()?.into(),
                ..Default::default()
            };
            loop {
                let before = p.rest.len();
                p.spaces();
                if p.rest.starts_with('>') || p.rest.starts_with("/>") {
                    break;
                }
                if p.rest.len() == before {
                    return Err(BAD);
                }
                let name = p.name()?.to_owned();
                p.spaces();
                p.rest = p.rest.strip_prefix('=').ok_or(BAD)?;
                p.spaces();
                let quote = p.rest.chars().next().ok_or(BAD)?;
                if !matches!(quote, '\'' | '"') {
                    return Err(BAD);
                }
                p.rest = &p.rest[1..];
                let raw = p.until(&quote.to_string())?;
                if raw.contains('<') || node.attrs.insert(name, decoded(raw)?).is_some() {
                    return Err(BAD);
                }
                if node.attrs.len() > 256 {
                    return Err(LIMIT);
                }
            }
            if let Some(rest) = p.rest.strip_prefix("/>") {
                p.rest = rest;
                stack.last_mut().ok_or(BAD)?.children.push(node);
            } else {
                p.rest = &p.rest[1..];
                stack.push(node);
            }
        } else {
            let end = p.rest.find('<').unwrap_or(p.rest.len());
            let raw = &p.rest[..end];
            p.rest = &p.rest[end..];
            if raw.contains("]]>") || (stack.len() == 1 && !raw.trim().is_empty()) {
                return Err(BAD);
            }
            stack.last_mut().ok_or(BAD)?.children.push(Element {
                content: decoded(raw)?,
                ..Default::default()
            });
        }
    }
    if stack.len() != 1 {
        return Err(BAD);
    }
    let mut root = stack.pop().ok_or(BAD)?;
    root.children.retain(|e| !e.name.is_empty());
    if root.children.len() != 1 {
        return Err(BAD);
    }
    Ok(root.children.remove(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workbook_xml_keeps_names_entities_and_rich_text_in_order() {
        let bytes = br#"<?xml version="1.0"?><s:sst xmlns:s="sheet"><s:si id='a&amp;b'><s:r><s:t>Tea &lt; &#x1F375;</s:t></s:r><![CDATA[ & ]]><s:r><s:t>coffee &#233;</s:t></s:r></s:si><!--end--></s:sst>"#;
        let xml = read(bytes).unwrap();
        assert!(xml.named("sst"));
        let si = xml.first("si").unwrap();
        assert_eq!(si.attr("id"), Some("a&b"));
        assert_eq!(si.text(), "Tea < 🍵 & coffee é");
        assert_eq!(si.all("r").count(), 2);
        let text = "<t>é &amp; tea</t>";
        for little in [true, false] {
            let mut bytes = if little {
                vec![255, 254]
            } else {
                vec![254, 255]
            };
            for n in text.encode_utf16() {
                bytes.extend(if little {
                    n.to_le_bytes()
                } else {
                    n.to_be_bytes()
                });
            }
            assert_eq!(read(&bytes).unwrap().text(), "é & tea");
        }
    }

    #[test]
    fn workbook_xml_normalizes_literal_lines_but_keeps_character_references() {
        for text in [
            "<t>A\r\nB\rC&#13;D</t>",
            "<t><![CDATA[A\r\nB\rC]]>&#13;D</t>",
        ] {
            assert_eq!(read(text.as_bytes()).unwrap().text(), "A\nB\nC\rD");
            let mut utf16 = vec![255, 254];
            for n in text.encode_utf16() {
                utf16.extend(n.to_le_bytes());
            }
            assert_eq!(read(&utf16).unwrap().text(), "A\nB\nC\rD");
        }
    }

    #[test]
    fn workbook_xml_refuses_broken_documents_and_entity_declarations() {
        for text in [
            "",
            "<a>",
            "<a/><b/>",
            "<a></b>",
            "<a x='1' x='2'/>",
            "<a x='&bad;'/>",
            "<a>&#0;</a>",
            "<a>&#xD800;</a>",
            "<a>\0</a>",
            "<a x='<'/>",
            "<a x='1'y='2'/>",
            "<a><![CDATA[bad</a>",
            "<a>]]></a>",
            "<!DOCTYPE a [<!ENTITY x SYSTEM 'file:///secret'>]><a>&x;</a>",
        ] {
            assert!(read(text.as_bytes()).is_err(), "{text}");
        }
        assert!(read(&[255, 254, 0]).is_err());
        assert!(read(&[255]).is_err());
    }

    #[test]
    fn workbook_xml_limits_depth_size_and_attribute_counts() {
        for text in [
            format!("{}{}", "<a>".repeat(65), "</a>".repeat(65)),
            format!("<a>{}</a>", "x".repeat(16 << 20)),
            format!(
                "<a {}/>",
                (0..257)
                    .map(|i| format!("a{i}='x'"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        ] {
            assert_eq!(read(text.as_bytes()).err(), Some(LIMIT));
        }
    }
}
