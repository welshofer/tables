//! Use the Mac's canonical string matching without changing the typed spelling.

#[cfg(target_os = "macos")]
pub(super) use tables_macos_auth::completion::Prefix;

#[cfg(not(target_os = "macos"))]
pub(super) struct Prefix {
    letters: usize,
    lower: String,
}

#[cfg(not(target_os = "macos"))]
impl Prefix {
    pub(super) fn new(text: &str) -> Option<Self> {
        Some(Self {
            letters: text.chars().count(),
            lower: text.to_lowercase(),
        })
    }

    pub(super) fn suffix<'a>(&self, text: &'a str) -> Option<&'a str> {
        let (end, _) = text.char_indices().nth(self.letters)?;
        (text[..end].to_lowercase() == self.lower).then_some(&text[end..])
    }
}
