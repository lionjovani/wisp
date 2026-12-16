//! Settings and JSON persistence in ~/Library/Application Support/app.wisp.launcher.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Opens the launcher. Uses the global-shortcut syntax: Alt, Shift, Control, Super (⌘).
    pub hotkey: String,
    pub clipboard_hotkey: String,
    pub snippets_hotkey: String,
    pub history_limit: usize,
    pub expand_snippets: bool,
    /// Bundle identifiers whose copies are never recorded.
    pub ignore_apps: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "Alt+Space".into(),
            clipboard_hotkey: "Alt+Super+C".into(),
            snippets_hotkey: String::new(),
            history_limit: 300,
            expand_snippets: true,
            ignore_apps: [
                "com.1password.1password",
                "com.agilebits.onepassword7",
                "com.bitwarden.desktop",
                "com.apple.keychainaccess",
                "com.apple.Passwords",
            ]
            .map(String::from)
            .to_vec(),
        }
    }
}

pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read(path)
        .ok()
        .and_then(|b| match serde_json::from_slice(&b) {
            Ok(v) => Some(v),
            Err(e) => {
                eprintln!("wisp: ignoring unreadable {}: {e}", path.display());
                None
            }
        })
        .unwrap_or_default()
}

/// Writes atomically, so a crash never leaves a half-written file behind.
pub fn save<T: Serialize>(path: &Path, value: &T) {
    let tmp = path.with_extension("tmp");
    let result = serde_json::to_vec_pretty(value)
        .map_err(std::io::Error::other)
        .and_then(|bytes| std::fs::write(&tmp, bytes))
        .and_then(|_| std::fs::rename(&tmp, path));
    if let Err(e) = result {
        eprintln!("wisp: could not save {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_settings_fill_defaults() {
        let s: Settings = serde_json::from_str(r#"{"hotkey":"Super+Space"}"#).unwrap();
        assert_eq!(s.hotkey, "Super+Space");
        assert_eq!(s.history_limit, 300);
        assert!(s.expand_snippets);
    }
}
