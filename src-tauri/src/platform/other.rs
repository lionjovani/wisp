//! Stand-ins so Wisp builds and runs on Linux while you work on it. The launcher
//! and viewers work; system-wide pasting and snippet expansion are macOS-only.

use crate::clipboard::Content;
use crate::snippets::Key;
use std::process::Command;
use std::sync::Mutex;
use tauri::{AppHandle, LogicalSize, PhysicalPosition, WebviewWindow};

static CLIPBOARD: Mutex<(i64, Option<Content>)> = Mutex::new((0, None));

pub fn change_count() -> i64 {
    CLIPBOARD.lock().unwrap().0
}

pub fn read_clipboard() -> Option<Content> {
    CLIPBOARD.lock().unwrap().1.clone()
}

pub fn clipboard_text() -> Option<String> {
    match read_clipboard() {
        Some(Content::Text(t)) => Some(t),
        _ => None,
    }
}

pub fn write_clipboard(content: &Content, _transient: bool) -> i64 {
    let mut c = CLIPBOARD.lock().unwrap();
    *c = (c.0 + 1, Some(content.clone()));
    c.0
}

pub struct Saved(Option<Content>);

pub fn save_clipboard() -> Saved {
    Saved(read_clipboard())
}

pub fn restore_clipboard(saved: Saved) -> i64 {
    let mut c = CLIPBOARD.lock().unwrap();
    *c = (c.0 + 1, saved.0);
    c.0
}

pub struct FrontApp {
    pub name: String,
    pub bundle_id: String,
    pub path: String,
}

pub fn frontmost_app() -> Option<FrontApp> {
    None
}

pub fn icon_png(_path: &str, _px: u32) -> Option<Vec<u8>> {
    None
}

pub fn post_paste() {}
pub fn post_backspaces(_n: usize) {}
pub fn post_left(_n: usize) {}

pub fn can_post_events(_prompt: bool) -> bool {
    true
}

pub fn start_key_listener(_on_key: Box<dyn FnMut(Key) + Send>) {}

pub fn deactivate(_app: &AppHandle) {}

pub fn configure_window(_window: &WebviewWindow) {}

pub fn show(window: &WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

/// Horizontally centred, a fifth of the way down the screen under the mouse.
pub fn place(app: &AppHandle, w: &WebviewWindow) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let Some(m) = monitor else { return };
    let area = m.work_area();
    let width = (crate::WIDTH * m.scale_factor()) as i32;
    let x = area.position.x + (area.size.width as i32 - width) / 2;
    let y = area.position.y + (area.size.height as f64 * 0.2) as i32;
    let _ = w.set_position(PhysicalPosition::new(x, y));
}

pub fn set_height(window: &WebviewWindow, height: f64) {
    let _ = window.set_size(LogicalSize::new(crate::WIDTH, height));
}

pub fn open(target: &str) {
    let _ = Command::new("xdg-open").arg(target).spawn();
}

pub fn open_app(path: &str) {
    let exec = crate::apps::desktop_field(std::path::Path::new(path), "Exec").unwrap_or_default();
    let cmd: Vec<&str> = exec.split_whitespace().filter(|a| !a.starts_with('%')).collect();
    if let Some((prog, args)) = cmd.split_first() {
        let _ = Command::new(prog).args(args).spawn();
    }
}

pub fn reveal(path: &str) {
    if let Some(dir) = std::path::Path::new(path).parent() {
        open(&dir.to_string_lossy());
    }
}

pub fn edit_file(path: &str) {
    open(path);
}

pub fn open_accessibility_settings() {}

pub fn launch_at_login() -> bool {
    false
}

pub fn set_launch_at_login(_enabled: bool) -> std::io::Result<()> {
    Ok(())
}

pub fn update_if_newer() {}
