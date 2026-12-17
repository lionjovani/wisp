//! Snippets: placeholder expansion and the keystroke buffer used for auto-expansion.

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Snippet {
    /// Optional in snippets.json: entries written by hand get one when loaded.
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub keyword: String,
    pub text: String,
}

#[derive(Debug, PartialEq)]
pub struct Expansion {
    pub text: String,
    /// How many characters sit after `{cursor}`, i.e. how far to press ← after pasting.
    pub cursor_back: usize,
}

/// Expands `{date}`, `{time}`, `{datetime}`, `{date:%Y-%m-%d}`, `{clipboard}`, `{uuid}`
/// and `{cursor}`. Anything else in braces is left exactly as written.
pub fn expand(template: &str, clipboard: Option<&str>, now: DateTime<Local>) -> Expansion {
    let mut out = String::with_capacity(template.len());
    let mut cursor: Option<usize> = None;
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let token = &after[..close];
        let (name, arg) = token.split_once(':').map_or((token, None), |(n, a)| (n, Some(a)));
        let ok = match (name, arg) {
            ("date", None) => write!(out, "{}", now.format("%-d %b %Y")).is_ok(),
            ("time", None) => write!(out, "{}", now.format("%H:%M")).is_ok(),
            ("datetime", None) => write!(out, "{}", now.format("%-d %b %Y %H:%M")).is_ok(),
            ("date" | "time", Some(fmt)) => {
                let mut s = String::new();
                let ok = write!(s, "{}", now.format(fmt)).is_ok();
                out.push_str(&s);
                ok
            }
            ("clipboard", None) => {
                out.push_str(clipboard.unwrap_or(""));
                true
            }
            ("uuid", None) => {
                out.push_str(&uuid());
                true
            }
            ("cursor", None) if cursor.is_none() => {
                cursor = Some(out.chars().count());
                true
            }
            _ => false,
        };
        if !ok {
            out.push('{');
            out.push_str(token);
            out.push('}');
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    let total = out.chars().count();
    Expansion { cursor_back: cursor.map_or(0, |c| total - c), text: out }
}

fn uuid() -> String {
    let mut b = [0u8; 16];
    let read = std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b));
    if read.is_err() {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        b = seed.to_le_bytes();
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]).to_uppercase()
}

/// A keystroke as seen by the auto-expansion listener.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // only macOS listens for keys
pub enum Key {
    Text(String),
    Backspace,
    /// Anything that moves the caret or is a shortcut: forget what was typed.
    Reset,
}

/// Rolling buffer of recently typed characters.
#[derive(Default)]
pub struct Expander {
    buf: Vec<char>,
}

impl Expander {
    const MAX: usize = 64;

    /// Feeds a key. Returns `(chars_to_delete, snippet_id)` when the buffer now ends
    /// with a snippet keyword; the longest matching keyword wins.
    pub fn feed(&mut self, key: Key, keywords: &[(String, String)]) -> Option<(usize, String)> {
        match key {
            Key::Reset => self.buf.clear(),
            Key::Backspace => {
                self.buf.pop();
            }
            Key::Text(s) => {
                self.buf.extend(s.chars());
                let excess = self.buf.len().saturating_sub(Self::MAX);
                self.buf.drain(..excess);
                let typed: String = self.buf.iter().collect();
                let hit = keywords
                    .iter()
                    .filter(|(kw, _)| kw.chars().count() >= 2 && typed.ends_with(kw.as_str()))
                    .max_by_key(|(kw, _)| kw.len())?;
                self.buf.clear();
                return Some((hit.0.chars().count(), hit.1.clone()));
            }
        }
        None
    }
}

/// Fills in what a hand-written snippets.json may leave out: ids and names.
pub fn tidy(list: &mut [Snippet]) {
    for (i, s) in list.iter_mut().enumerate() {
        if s.id.is_empty() {
            s.id = format!("s-file-{i}");
        }
        if s.name.trim().is_empty() {
            s.name = if s.keyword.is_empty() { s.text.lines().next().unwrap_or("Untitled").chars().take(40).collect() } else { s.keyword.clone() };
        }
    }
}

pub fn defaults() -> Vec<Snippet> {
    let s = |id: &str, name: &str, keyword: &str, text: &str| Snippet {
        id: id.into(),
        name: name.into(),
        keyword: keyword.into(),
        text: text.into(),
    };
    vec![
        s("s-shrug", "Shrug", ";shrug", r"¯\_(ツ)_/¯"),
        s("s-date", "Today's date", ";date", "{date}"),
        s("s-stamp", "Timestamp", ";now", "{date:%Y-%m-%d} {time}"),
        s("s-link", "Markdown link", ";link", "[{cursor}]({clipboard})"),
        s("s-thanks", "Thanks reply", ";ty", "Hi,\n\nThanks so much for reaching out. {cursor}\n\nBest,\n"),
        s("s-uuid", "New UUID", ";uuid", "{uuid}"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 16, 9, 5, 0).unwrap()
    }

    #[test]
    fn placeholders() {
        let e = expand("Today is {date} at {time}.", None, at());
        assert_eq!(e.text, "Today is 16 Dec 2026 at 09:05.");
        assert_eq!(expand("{date:%Y-%m-%d}", None, at()).text, "2026-12-16");
        assert_eq!(expand("{unknown} {", None, at()).text, "{unknown} {");
        assert_eq!(expand("{date:%Q}", None, at()).text, "{date:%Q}");
        let e = expand("[{cursor}]({clipboard})", Some("https://x.y"), at());
        assert_eq!(e.text, "[](https://x.y)");
        assert_eq!(e.cursor_back, 14);
        assert_eq!(expand("{uuid}", None, at()).text.len(), 36);
    }

    #[test]
    fn expander() {
        // Both keywords end at the same keystroke: the longer one wins.
        let kws = vec![(";sig".to_string(), "a".to_string()), ("ig".to_string(), "b".to_string())];
        let mut x = Expander::default();
        let mut feed = |s: &str| s.chars().map(|c| x.feed(Key::Text(c.into()), &kws)).last().flatten();
        assert_eq!(feed("hello ;si"), None);
        assert_eq!(feed("g"), Some((4, "a".into())));
        let mut x = Expander::default();
        x.feed(Key::Text("i".into()), &kws);
        x.feed(Key::Reset, &kws);
        assert_eq!(x.feed(Key::Text("g".into()), &kws), None);
        x.feed(Key::Text("x".into()), &kws);
        x.feed(Key::Backspace, &kws);
        x.feed(Key::Text("i".into()), &kws);
        assert_eq!(x.feed(Key::Text("g".into()), &kws), Some((2, "b".into())));
    }
}
