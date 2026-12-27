use super::{
    Canvas, Project,
    commands::{Press, Target},
};
use crate::engine::{Pos, Value};
use rune::{LiveRegion, Phase, Tx};
use uuid::Uuid;

pub(super) struct Link {
    table: Uuid,
    at: Pos,
    url: String,
}

fn domain(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    if host.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
        return host.parse::<std::net::Ipv4Addr>().is_ok();
    }
    host.split('.').all(|part| {
        !part.is_empty()
            && part.len() <= 63
            && part.starts_with(char::is_alphanumeric)
            && part.ends_with(char::is_alphanumeric)
            && part.chars().all(|c| c.is_alphanumeric() || c == '-')
    })
}

fn port(port: Option<&str>) -> bool {
    port.is_none_or(|port| {
        !port.is_empty() && port.bytes().all(|c| c.is_ascii_digit()) && port.parse::<u16>().is_ok()
    })
}

fn host(authority: &str) -> bool {
    let authority = match authority.rsplit_once('@') {
        Some((user, host)) if !user.is_empty() && !user.contains('@') => host,
        Some(_) => return false,
        None => authority,
    };
    if let Some(rest) = authority.strip_prefix('[') {
        let Some((ip, after)) = rest.split_once(']') else {
            return false;
        };
        let number = after.strip_prefix(':');
        ip.parse::<std::net::Ipv6Addr>().is_ok()
            && (after.is_empty() || number.is_some())
            && port(number)
    } else {
        let (name, number) = authority
            .rsplit_once(':')
            .map_or((authority, None), |(name, port)| (name, Some(port)));
        domain(name) && port(number)
    }
}

fn decoded(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut out = parts.next()?.as_bytes().to_vec();
    for part in parts {
        part.chars().next()?.is_ascii_hexdigit().then_some(())?;
        out.push(u8::from_str_radix(part.get(..2)?, 16).ok()?);
        out.extend_from_slice(part.get(2..)?.as_bytes());
    }
    String::from_utf8(out).ok()
}

fn address(text: &str) -> Option<String> {
    let text = text.trim();
    let head = text.split(['/', '?', '#']).next()?;
    let url = if !head.contains(':') && head.contains('@') {
        format!("mailto:{text}")
    } else if !head.contains(':')
        && head
            .rsplit_once('.')
            .is_some_and(|(_, end)| end.len() >= 2 && end.chars().all(|c| c.is_ascii_alphabetic()))
    {
        format!("https://{text}")
    } else {
        text.to_string()
    };
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || "\"<>\\".contains(c))
    {
        return None;
    }
    if decoded(&url)?.contains('\0') {
        return None;
    }
    let (scheme, rest) = url.split_once(':')?;
    let scheme = scheme.to_ascii_lowercase();
    match scheme.as_str() {
        "http" | "https" => {
            let after = rest.strip_prefix("//")?;
            let authority = after.split(['/', '?', '#']).next()?;
            if !host(authority) || after[authority.len()..].contains(['[', ']']) {
                return None;
            }
        }
        "mailto" => {
            if rest.contains('#') || rest.split('?').next()?.contains('/') {
                return None;
            }
            let (name, host) = rest.split('?').next()?.split_once('@')?;
            let name = decoded(name)?;
            if name.split('.').any(str::is_empty)
                || !name
                    .chars()
                    .all(|c| c.is_alphanumeric() || ".!#$%&'*+-/=?^_`{|}~".contains(c))
                || !domain(host)
            {
                return None;
            }
        }
        _ => return None,
    }
    Some(format!("{scheme}:{rest}"))
}

impl Project {
    pub(super) fn link_at(&self, i: usize, at: Pos) -> Option<Link> {
        Some(Link {
            table: self.tables.get(i)?.id,
            at,
            url: self.cell_link(i, at)?,
        })
    }

    pub(super) fn cell_link(&self, i: usize, at: Pos) -> Option<String> {
        if !self.tables.get(i)?.visible(at) {
            return None;
        }
        let Value::Text(text) = self.results.value(i, at) else {
            return None;
        };
        match self.results.link(i, at) {
            Some(url) => address(url),
            None if self.tables[i]
                .sheet
                .cell(at)
                .is_some_and(|cell| cell.is_formula()) =>
            {
                None
            }
            None => address(&text),
        }
    }
}

impl Canvas {
    pub(super) fn active_link(&self) -> Option<String> {
        let p = self.project();
        if self.is_typing()
            || self.link_draft
            || self.renaming.is_some()
            || !p.cells_selected()
            || !p.range().is_single()
        {
            return None;
        }
        p.cell_link(p.active.0, p.active.1)
    }

    pub(super) fn link_action(&mut self, id: &str, tx: &mut Tx) {
        let p = self.project();
        let link = p.link_at(p.active.0, p.active.1);
        self.use_link(link.as_ref(), id, tx);
    }

    pub(super) fn use_link(&mut self, link: Option<&Link>, id: &str, tx: &mut Tx) {
        let p = self.project();
        let current = link.and_then(|link| {
            let i = p.tables.iter().position(|t| t.id == link.table)?;
            let url = p.cell_link(i, link.at)?;
            (url == link.url).then_some(url)
        });
        let Some(url) = current else {
            let message = "This link is no longer available. Select the cell again.";
            self.notice = Some(message);
            tx.announce(message, LiveRegion::Assertive);
            return;
        };
        if self.busy()
            || self.is_typing()
            || self.link_draft
            || (tx.text_focused() && tx.focused() != Some("quick-query"))
            || self.pressing
            || self.panning
        {
            return;
        }
        if id == "copy-link" {
            tx.copy(url);
            self.clip = None;
            self.table_clip = None;
            self.say("Link copied.".into(), tx);
        } else if tx.open_url(&url).is_err() {
            let message = "Couldn’t open this link.";
            self.notice = Some(message);
            tx.announce(message, LiveRegion::Assertive);
        }
    }

    pub(super) fn link_pointer(&mut self, i: usize, target: Target, d: Press, tx: &mut Tx) -> bool {
        match d.phase {
            Phase::Down => {
                self.link_press = match target {
                    Target::Cell(at)
                        if d.cmd
                            && !self.busy()
                            && !self.is_typing()
                            && self.chart_data.is_none() =>
                    {
                        self.project().link_at(i, at)
                    }
                    _ => None,
                };
                if self.link_press.is_some()
                    && let Target::Cell(at) = target
                {
                    self.deselect_chart();
                    self.raise(i);
                    let p = self.project_mut();
                    p.selected.clear();
                    p.active = (i, at);
                    p.far = None;
                    return true;
                }
            }
            Phase::Move => self.link_press = None,
            Phase::Up => {
                let link = self.link_press.take();
                if d.cmd && !d.cancelled && link.is_some() {
                    self.use_link(link.as_ref(), "open-link", tx);
                    return true;
                }
            }
        }
        false
    }
}
