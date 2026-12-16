//! Finds launchable applications. On macOS: .app bundles in the usual folders
//! (one level of sub-folders, e.g. /Applications/Setapp). Elsewhere: .desktop files,
//! so the launcher is usable while developing on Linux.

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
pub struct App {
    pub name: String,
    pub path: String,
}

#[cfg(target_os = "macos")]
pub fn scan() -> Vec<App> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let roots = [
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Library/CoreServices/Applications"),
        home.join("Applications"),
    ];
    let mut apps = vec![App { name: "Finder".into(), path: "/System/Library/CoreServices/Finder.app".into() }];
    for root in &roots {
        collect(root, 0, &mut apps);
    }
    finish(apps)
}

#[cfg(target_os = "macos")]
fn collect(dir: &Path, depth: u8, out: &mut Vec<App>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if let Some(stem) = name.strip_suffix(".app") {
            out.push(App { name: stem.to_string(), path: path.to_string_lossy().into_owned() });
        } else if depth < 2 && path.is_dir() {
            collect(&path, depth + 1, out);
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn scan() -> Vec<App> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let dirs = [PathBuf::from("/usr/share/applications"), home.join(".local/share/applications")];
    let mut apps = Vec::new();
    for dir in &dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for path in entries.flatten().map(|e| e.path()) {
            if path.extension().is_some_and(|e| e == "desktop") {
                if let Some(name) = desktop_field(&path, "Name").filter(|_| desktop_field(&path, "NoDisplay").as_deref() != Some("true")) {
                    apps.push(App { name, path: path.to_string_lossy().into_owned() });
                }
            }
        }
    }
    finish(apps)
}

#[cfg(not(target_os = "macos"))]
pub fn desktop_field(path: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let prefix = format!("{key}=");
    text.lines().find_map(|l| l.strip_prefix(&prefix)).map(str::to_string)
}

fn finish(mut apps: Vec<App>) -> Vec<App> {
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    apps
}
