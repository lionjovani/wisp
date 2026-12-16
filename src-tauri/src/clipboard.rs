//! Clipboard history: newest first, de-duplicated by content, capped in size.
//! Pure data; reading and writing the system pasteboard lives in `platform`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Text(String),
    Image { png: Vec<u8>, width: u32, height: u32 },
    Files(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Image,
    Files,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    pub kind: Kind,
    /// The text, or the file paths one per line.
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_path: Option<String>,
    pub hash: u64,
    pub ts: i64,
}

#[derive(Default, Serialize, Deserialize)]
pub struct History {
    pub clips: Vec<Clip>,
    #[serde(default)]
    next_id: u64,
}

pub struct Source {
    pub app: Option<String>,
    pub app_path: Option<String>,
}

impl History {
    /// Records a copy. A copy that is already in the history moves to the top.
    /// Returns the clips that fell off the end, so their image files can be deleted.
    pub fn add(&mut self, content: &Content, src: Source, now: i64, limit: usize) -> Vec<Clip> {
        let hash = hash_of(content);
        if let Some(i) = self.clips.iter().position(|c| c.hash == hash) {
            let mut c = self.clips.remove(i);
            c.ts = now;
            c.app = src.app.or(c.app);
            c.app_path = src.app_path.or(c.app_path);
            self.clips.insert(0, c);
            return Vec::new();
        }
        self.next_id += 1;
        let (kind, text, image, width, height) = match content {
            Content::Text(t) => (Kind::Text, t.clone(), None, 0, 0),
            Content::Image { width, height, .. } => (Kind::Image, String::new(), Some(format!("{hash:016x}.png")), *width, *height),
            Content::Files(p) => (Kind::Files, p.join("\n"), None, 0, 0),
        };
        let clip = Clip { id: self.next_id, kind, text, image, width, height, app: src.app, app_path: src.app_path, hash, ts: now };
        self.clips.insert(0, clip);
        let keep = limit.max(1);
        if self.clips.len() > keep {
            self.clips.split_off(keep)
        } else {
            Vec::new()
        }
    }

    pub fn touch(&mut self, id: u64, now: i64) {
        if let Some(i) = self.clips.iter().position(|c| c.id == id) {
            let mut c = self.clips.remove(i);
            c.ts = now;
            self.clips.insert(0, c);
        }
    }

    pub fn remove(&mut self, id: u64) -> Option<Clip> {
        let i = self.clips.iter().position(|c| c.id == id)?;
        Some(self.clips.remove(i))
    }

    pub fn get(&self, id: u64) -> Option<&Clip> {
        self.clips.iter().find(|c| c.id == id)
    }

    /// Every word of the query must appear in the clip text or its source app.
    pub fn search(&self, query: &str) -> Vec<&Clip> {
        let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.clips
            .iter()
            .filter(|c| {
                if terms.is_empty() {
                    return true;
                }
                let hay = format!("{} {}", c.text, c.app.as_deref().unwrap_or("")).to_lowercase();
                let hay = if c.kind == Kind::Image { format!("{hay} image") } else { hay };
                terms.iter().all(|t| hay.contains(t))
            })
            .collect()
    }
}

/// FNV-1a: stable across Rust releases, unlike `DefaultHasher`.
pub fn hash_of(content: &Content) -> u64 {
    let (tag, bytes): (u8, &[u8]) = match content {
        Content::Text(t) => (1, t.as_bytes()),
        Content::Image { png, .. } => (2, png),
        Content::Files(p) => return hash_bytes(3, p.join("\n").as_bytes()),
    };
    hash_bytes(tag, bytes)
}

fn hash_bytes(tag: u8, bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in std::iter::once(&tag).chain(bytes) {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(app: &str) -> Source {
        Source { app: Some(app.into()), app_path: None }
    }

    #[test]
    fn dedupe_cap_search() {
        let mut h = History::default();
        h.add(&Content::Text("alpha".into()), src("Notes"), 1, 3);
        h.add(&Content::Text("beta gamma".into()), src("Safari"), 2, 3);
        h.add(&Content::Text("alpha".into()), src("Mail"), 3, 3);
        assert_eq!(h.clips.len(), 2);
        assert_eq!(h.clips[0].text, "alpha");
        assert_eq!(h.clips[0].app.as_deref(), Some("Mail"));
        h.add(&Content::Files(vec!["/a".into(), "/b".into()]), src("Finder"), 4, 3);
        let gone = h.add(&Content::Text("delta".into()), src("Notes"), 5, 3);
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].text, "beta gamma");
        assert_eq!(h.search("ALP").len(), 1);
        assert_eq!(h.search("finder /b").len(), 1);
        assert_eq!(h.search("").len(), 3);
        let id = h.clips[2].id;
        h.touch(id, 9);
        assert_eq!(h.clips[0].id, id);
        assert!(h.remove(id).is_some());
        assert!(h.get(id).is_none());
    }
}
