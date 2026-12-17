// Wisp — a tiny, keyboard-first launcher for macOS: apps, clipboard history, snippets.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod clipboard;
mod knowledge;
mod matcher;
mod platform;
mod snippets;
mod store;

use clipboard::{Clip, Content, History, Kind, Source};
use knowledge::Knowledge;
use serde::Serialize;
use snippets::{Expander, Snippet};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};
use store::Settings;
use tauri::http::Response;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// Window width in points. Heights come from the UI, which knows what it shows.
pub const WIDTH: f64 = 700.0;
const ICON_PX: u32 = 80;

struct Wisp {
    dir: PathBuf,
    apps: RwLock<Vec<apps::App>>,
    history: Mutex<History>,
    snippets: Mutex<Vec<Snippet>>,
    knowledge: Mutex<Knowledge>,
    settings: RwLock<Settings>,
    /// (keyword, snippet id) pairs the expander watches for.
    keywords: RwLock<Vec<(String, String)>>,
    icons: Mutex<HashMap<String, Arc<Vec<u8>>>>,
    mode: Mutex<&'static str>,
    visible: AtomicBool,
    presented: AtomicBool,
    paused: AtomicBool,
    expanding: AtomicBool,
    expander_started: AtomicBool,
    /// The last pasteboard change we made ourselves, so we don't record it.
    own_change: AtomicI64,
    menu: Mutex<Option<(CheckMenuItem<Wry>, CheckMenuItem<Wry>)>>,
}

impl Wisp {
    fn load(dir: PathBuf) -> (Self, bool) {
        let snippets_path = dir.join("snippets.json");
        let first_run = !snippets_path.exists();
        let mut snippets = if first_run { snippets::defaults() } else { store::load(&snippets_path) };
        snippets::tidy(&mut snippets);
        let wisp = Wisp {
            apps: RwLock::new(Vec::new()),
            history: Mutex::new(store::load(&dir.join("clipboard.json"))),
            snippets: Mutex::new(snippets),
            knowledge: Mutex::new(store::load(&dir.join("knowledge.json"))),
            settings: RwLock::new(store::load(&dir.join("settings.json"))),
            keywords: RwLock::new(Vec::new()),
            icons: Mutex::new(HashMap::new()),
            mode: Mutex::new("main"),
            visible: AtomicBool::new(false),
            presented: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            expanding: AtomicBool::new(false),
            expander_started: AtomicBool::new(false),
            own_change: AtomicI64::new(-1),
            menu: Mutex::new(None),
            dir,
        };
        if first_run {
            wisp.save_snippets();
            store::save(&wisp.path("settings.json"), &*wisp.settings.read().unwrap());
        }
        wisp.refresh_keywords();
        (wisp, first_run)
    }

    fn path(&self, file: &str) -> PathBuf {
        self.dir.join(file)
    }

    fn save_history(&self) {
        let json = serde_json::to_vec(&*self.history.lock().unwrap()).unwrap_or_default();
        let tmp = self.path("clipboard.tmp");
        if std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, self.path("clipboard.json"))).is_err() {
            eprintln!("wisp: could not save clipboard history");
        }
    }

    fn save_snippets(&self) {
        store::save(&self.path("snippets.json"), &*self.snippets.lock().unwrap());
    }

    fn refresh_keywords(&self) {
        let kws = self.snippets.lock().unwrap().iter().filter(|s| !s.keyword.is_empty()).map(|s| (s.keyword.clone(), s.id.clone())).collect();
        *self.keywords.write().unwrap() = kws;
    }
}

fn now() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

// ---------- showing & hiding ----------

/// Hotkey / tray entry point. Asks the UI to get ready; the UI answers with `present`
/// once it has rendered, so the window never flashes stale content.
fn summon(app: &AppHandle, mode: &'static str) {
    let state = app.state::<Wisp>();
    let visible = state.visible.load(SeqCst);
    let same = std::mem::replace(&mut *state.mode.lock().unwrap(), mode) == mode;
    if visible && same {
        return hide(app, true);
    }
    if !visible {
        state.presented.store(false, SeqCst);
        let handle = app.clone();
        std::thread::spawn(move || {
            *handle.state::<Wisp>().apps.write().unwrap() = apps::scan();
            std::thread::sleep(Duration::from_millis(300));
            if !handle.state::<Wisp>().presented.load(SeqCst) {
                show_window(&handle, None); // the UI didn't answer: show anyway
            }
        });
    }
    let _ = app.emit_to("main", "wisp:show", mode);
}

fn show_window(app: &AppHandle, height: Option<f64>) {
    let state = app.state::<Wisp>();
    let Some(w) = window(app) else { return };
    state.presented.store(true, SeqCst);
    if let Some(h) = height {
        platform::set_height(&w, h);
    }
    if !state.visible.swap(true, SeqCst) {
        platform::place(app, &w);
    }
    platform::show(&w);
}

fn hide(app: &AppHandle, restore_focus: bool) {
    let state = app.state::<Wisp>();
    if !state.visible.swap(false, SeqCst) {
        return;
    }
    if let Some(w) = window(app) {
        let _ = w.hide();
    }
    let _ = app.emit_to("main", "wisp:hidden", ());
    if restore_focus {
        platform::deactivate(app);
    }
}

// ---------- launcher ----------

#[derive(Serialize)]
struct Item {
    id: String,
    title: String,
    subtitle: String,
    icon: Option<String>,
    glyph: Option<&'static str>,
}

struct Command {
    id: &'static str,
    title: String,
    subtitle: &'static str,
    glyph: &'static str,
    aliases: &'static [&'static str],
}

fn commands(state: &Wisp) -> Vec<Command> {
    let c = |id, title: &str, subtitle, glyph, aliases| Command { id, title: title.to_string(), subtitle, glyph, aliases };
    let paused = state.paused.load(SeqCst);
    let expand = state.settings.read().unwrap().expand_snippets;
    let mut v = vec![
        c("clipboard", "Clipboard History", "Browse and paste anything you've copied", "clipboard", &["clip", "clipboard", "history", "paste"]),
        c("snippets", "Snippets", "Browse, edit and paste your snippets", "snippet", &["snip", "snippets"]),
        c("new-snippet", "New Snippet", "Save text you type often under a keyword", "plus", &["new snippet", "add snippet", "create snippet"]),
        if paused {
            c("pause", "Resume Clipboard Recording", "Wisp is not recording what you copy", "play", &["resume", "pause", "private"])
        } else {
            c("pause", "Pause Clipboard Recording", "Stop recording copies until you resume or restart Wisp", "pause", &["pause", "private", "incognito"])
        },
        c("clear", "Clear Clipboard History", "Remove every item from the history", "trash", &["clear", "clear clipboard", "delete history"]),
        if expand {
            c("expand", "Turn Off Snippet Expansion", "Snippet keywords currently expand as you type, in any app", "bolt", &["expand", "expansion"])
        } else {
            c("expand", "Turn On Snippet Expansion", "Expand snippet keywords as you type, in any app", "bolt", &["expand", "expansion"])
        },
        if platform::launch_at_login() {
            c("login", "Don't Open at Login", "Wisp currently starts when you log in", "power", &["login", "startup"])
        } else {
            c("login", "Open at Login", "Start Wisp automatically when you log in", "power", &["login", "startup"])
        },
        c("settings", "Wisp Settings", "Hotkeys, history size and ignored apps", "gear", &["settings", "preferences", "hotkey", "shortcut", "config"]),
        c("snippets-file", "Edit Snippets File", "Add or remove snippets by hand in snippets.json", "snippet", &["snippets file", "snippets json", "edit snippets"]),
        c("quit", "Quit Wisp", "Stop Wisp. Hotkeys and clipboard recording stop too", "quit", &["quit", "exit"]),
    ];
    if !platform::can_post_events(false) {
        v.push(c("access", "Allow Wisp to Paste", "Grant Accessibility access so ↩ pastes into your app", "lock", &["accessibility", "permission", "access"]));
    }
    v
}

#[tauri::command]
fn search(state: State<Wisp>, query: String) -> Vec<Item> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let t = now();
    let knowledge = state.knowledge.lock().unwrap();
    let mut out: Vec<(f32, Item)> = Vec::new();
    for app in state.apps.read().unwrap().iter() {
        if let Some(s) = matcher::score(q, &app.name) {
            let id = format!("app:{}", app.path);
            let boost = knowledge.boost(q, &id, t);
            out.push((s + boost, Item { id, title: app.name.clone(), subtitle: app.path.clone(), icon: Some(app.path.clone()), glyph: None }));
        }
    }
    if q.chars().count() >= 2 {
        for c in commands(&state) {
            let names = std::iter::once(c.title.as_str()).chain(c.aliases.iter().copied());
            if let Some(s) = names.filter_map(|n| matcher::score(q, n)).reduce(f32::max) {
                let id = format!("cmd:{}", c.id);
                let boost = knowledge.boost(q, &id, t);
                out.push((s + boost, Item { id, title: c.title, subtitle: c.subtitle.into(), icon: None, glyph: Some(c.glyph) }));
            }
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().take(36).map(|(_, item)| item).collect()
}

/// Runs a launcher result. May answer `mode:<name>` or `toast:<message>` for the UI.
#[tauri::command]
fn activate(app: AppHandle, state: State<Wisp>, id: String, query: String, alt: bool) -> Option<String> {
    state.knowledge.lock().unwrap().record(&query, &id, now());
    store::save(&state.path("knowledge.json"), &*state.knowledge.lock().unwrap());
    if let Some(path) = id.strip_prefix("app:") {
        hide(&app, false);
        if alt {
            platform::reveal(path);
        } else {
            platform::open_app(path);
        }
        return None;
    }
    let toast = |m: &str| Some(format!("toast:{m}"));
    match id.strip_prefix("cmd:").unwrap_or_default() {
        "clipboard" => Some("mode:clipboard".into()),
        "snippets" => Some("mode:snippets".into()),
        "new-snippet" => Some("mode:new-snippet".into()),
        "pause" => toast(if toggle_pause(&app) { "Clipboard recording paused" } else { "Clipboard recording resumed" }),
        "expand" => toast(if toggle_expand(&app) { "Snippets expand as you type" } else { "Snippet expansion is off" }),
        "clear" => {
            let gone = std::mem::take(&mut state.history.lock().unwrap().clips);
            remove_images(&state, &gone);
            state.save_history();
            toast("Clipboard history cleared")
        }
        "login" => {
            let on = !platform::launch_at_login();
            match platform::set_launch_at_login(on) {
                Ok(()) => toast(if on { "Wisp will open at login" } else { "Wisp won't open at login" }),
                Err(e) => toast(&format!("Couldn't change the login item: {e}")),
            }
        }
        "access" => {
            hide(&app, true);
            platform::can_post_events(true);
            platform::open_accessibility_settings();
            None
        }
        "settings" => Some("mode:settings".into()),
        "snippets-file" => {
            edit_data_file(&app, "snippets.json");
            None
        }
        "quit" => {
            app.exit(0);
            None
        }
        _ => None,
    }
}

fn toggle_pause(app: &AppHandle) -> bool {
    let state = app.state::<Wisp>();
    let paused = !state.paused.fetch_xor(true, SeqCst);
    sync_menu(&state);
    paused
}

fn toggle_expand(app: &AppHandle) -> bool {
    let state = app.state::<Wisp>();
    let on = {
        let mut s = state.settings.write().unwrap();
        s.expand_snippets = !s.expand_snippets;
        store::save(&state.path("settings.json"), &*s);
        s.expand_snippets
    };
    if on {
        start_expander(app);
    }
    sync_menu(&state);
    on
}

fn open_settings(app: &AppHandle) {
    summon(app, "settings");
}

fn edit_data_file(app: &AppHandle, name: &str) {
    hide(app, true);
    platform::edit_file(&app.state::<Wisp>().path(name).to_string_lossy());
}

#[tauri::command]
fn present(app: AppHandle, height: f64) {
    show_window(&app, Some(height));
}

#[tauri::command]
fn resize(window: WebviewWindow, height: f64) {
    platform::set_height(&window, height);
}

#[tauri::command]
fn dismiss(app: AppHandle) {
    hide(&app, true);
}

#[tauri::command]
fn settings_get(state: State<Wisp>) -> Settings {
    state.settings.read().unwrap().clone()
}

/// Saves settings from the settings view. Fails, keeping the old settings, if a
/// shortcut can't be used.
#[tauri::command]
fn settings_save(app: AppHandle, settings: Settings) -> Result<(), String> {
    let state = app.state::<Wisp>();
    let old = state.settings.read().unwrap().clone();
    let failed = apply_settings(&app, settings.clone());
    if !failed.is_empty() {
        apply_settings(&app, old);
        return Err(failed.join(" · "));
    }
    store::save(&state.path("settings.json"), &settings);
    Ok(())
}

/// Opens settings.json or snippets.json in the default text editor.
#[tauri::command]
fn open_data_file(app: AppHandle, name: String) {
    if name == "settings.json" || name == "snippets.json" {
        edit_data_file(&app, &name);
    }
}

// ---------- clipboard history ----------

#[derive(Serialize)]
struct ClipView {
    id: u64,
    kind: Kind,
    title: String,
    text: String,
    chars: usize,
    words: usize,
    lines: usize,
    image: Option<String>,
    width: u32,
    height: u32,
    files: Vec<String>,
    app: Option<String>,
    app_path: Option<String>,
    ts: i64,
}

fn clip_view(c: &Clip) -> ClipView {
    let title = match c.kind {
        Kind::Image => format!("Image {} × {}", c.width, c.height),
        Kind::Files => {
            let names: Vec<&str> = c.text.lines().map(|p| p.rsplit('/').next().unwrap_or(p)).collect();
            if names.len() == 1 { names[0].to_string() } else { format!("{} files: {}", names.len(), names.join(", ")) }
        }
        Kind::Text => {
            let line = c.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
            line.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(140).collect()
        }
    };
    ClipView {
        id: c.id,
        kind: c.kind,
        title,
        text: c.text.chars().take(3000).collect(),
        chars: c.text.chars().count(),
        words: c.text.split_whitespace().count(),
        lines: c.text.lines().count(),
        image: c.image.clone(),
        width: c.width,
        height: c.height,
        files: if c.kind == Kind::Files { c.text.lines().map(String::from).collect() } else { Vec::new() },
        app: c.app.clone(),
        app_path: c.app_path.clone(),
        ts: c.ts,
    }
}

#[tauri::command]
fn clips(state: State<Wisp>, query: String) -> Vec<ClipView> {
    state.history.lock().unwrap().search(&query).into_iter().take(200).map(clip_view).collect()
}

#[tauri::command]
fn clip_text(state: State<Wisp>, id: u64) -> Option<String> {
    state.history.lock().unwrap().get(id).map(|c| c.text.clone())
}

/// Puts a clip back on the clipboard and, unless `paste` is false, pastes it
/// into the app you were using.
#[tauri::command]
fn clip_paste(app: AppHandle, state: State<Wisp>, id: u64, paste: bool) -> Result<(), String> {
    let clip = state.history.lock().unwrap().get(id).cloned().ok_or("That item is no longer in the history")?;
    let content = match clip.kind {
        Kind::Text => Content::Text(clip.text.clone()),
        Kind::Files => Content::Files(clip.text.lines().map(String::from).collect()),
        Kind::Image => {
            let file = clip.image.as_deref().unwrap_or_default();
            let png = std::fs::read(state.path("clips").join(file)).map_err(|_| "The image file is missing")?;
            Content::Image { png, width: clip.width, height: clip.height }
        }
    };
    state.history.lock().unwrap().touch(id, now());
    state.save_history();
    state.own_change.store(platform::write_clipboard(&content, false), SeqCst);
    hide(&app, true);
    if paste && platform::can_post_events(true) {
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(120)); // let the previous app take focus
            platform::post_paste();
        });
    }
    Ok(())
}

#[tauri::command]
fn clip_delete(app: AppHandle, state: State<Wisp>, id: u64) {
    let removed = state.history.lock().unwrap().remove(id);
    if let Some(clip) = removed {
        remove_images(&state, &[clip]);
        state.save_history();
        let _ = app.emit_to("main", "wisp:clips", ());
    }
}

fn remove_images(state: &Wisp, clips: &[Clip]) {
    for img in clips.iter().filter_map(|c| c.image.as_deref()) {
        let _ = std::fs::remove_file(state.path("clips").join(img));
    }
}

/// Picks up hand edits to snippets.json. A file that doesn't parse yet (say,
/// half-saved) is ignored, so the snippets in memory stay as they were.
fn reload_snippets(state: &Wisp, path: &Path) {
    let parsed = std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|b| serde_json::from_slice::<Vec<Snippet>>(&b).map_err(|e| e.to_string()));
    match parsed {
        Ok(mut list) => {
            snippets::tidy(&mut list);
            *state.snippets.lock().unwrap() = list;
            state.refresh_keywords();
        }
        Err(e) => eprintln!("wisp: ignoring snippets.json until it parses: {e}"),
    }
}

/// Polls the pasteboard (macOS has no change notification), settings.json and snippets.json.
fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        let state = app.state::<Wisp>();
        let mut last = platform::change_count();
        let settings_path = state.path("settings.json");
        let snippets_path = state.path("snippets.json");
        let mtime = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let mut settings_seen = mtime(&settings_path);
        let mut snippets_seen = mtime(&snippets_path);
        let mut tick = 0u64;
        loop {
            tick = tick.wrapping_add(1);
            std::thread::sleep(Duration::from_millis(400));
            if tick % 5 == 0 && mtime(&settings_path) != settings_seen {
                settings_seen = mtime(&settings_path);
                apply_settings(&app, store::load(&settings_path));
            }
            if tick % 5 == 0 && mtime(&snippets_path) != snippets_seen {
                snippets_seen = mtime(&snippets_path);
                reload_snippets(&state, &snippets_path);
            }
            let count = platform::change_count();
            if count == last {
                continue;
            }
            last = count;
            if count == state.own_change.load(SeqCst) || state.paused.load(SeqCst) {
                continue;
            }
            let Some(content) = platform::read_clipboard() else { continue };
            let front = platform::frontmost_app();
            let (limit, ignored) = {
                let s = state.settings.read().unwrap();
                (s.history_limit, front.as_ref().is_some_and(|f| s.ignore_apps.contains(&f.bundle_id)))
            };
            let too_big = match &content {
                Content::Text(t) => t.len() > 2_000_000,
                Content::Image { png, .. } => png.len() > 30_000_000,
                Content::Files(_) => false,
            };
            if ignored || too_big {
                continue;
            }
            if let Content::Image { png, .. } = &content {
                let file = state.path("clips").join(format!("{:016x}.png", clipboard::hash_of(&content)));
                if !file.exists() && std::fs::write(&file, png).is_err() {
                    continue;
                }
            }
            let src = Source { app: front.as_ref().map(|f| f.name.clone()), app_path: front.map(|f| f.path) };
            let gone = state.history.lock().unwrap().add(&content, src, now(), limit);
            remove_images(&state, &gone);
            state.save_history();
            let _ = app.emit_to("main", "wisp:clips", ());
        }
    });
}

/// Applies settings and returns a message for each hotkey that couldn't be registered.
fn apply_settings(app: &AppHandle, fresh: Settings) -> Vec<String> {
    let state = app.state::<Wisp>();
    let old = std::mem::replace(&mut *state.settings.write().unwrap(), fresh.clone());
    let mut failed = Vec::new();
    if (&old.hotkey, &old.clipboard_hotkey, &old.snippets_hotkey) != (&fresh.hotkey, &fresh.clipboard_hotkey, &fresh.snippets_hotkey) {
        failed = register_hotkeys(app, &fresh);
    }
    if fresh.expand_snippets {
        start_expander(app);
    }
    sync_menu(&state);
    failed
}

// ---------- snippets ----------

#[derive(Serialize)]
struct SnippetView {
    id: String,
    name: String,
    keyword: String,
    text: String,
    preview: String,
}

#[tauri::command]
fn snippets(state: State<Wisp>, query: String) -> Vec<SnippetView> {
    let clip = platform::clipboard_text();
    let now = chrono::Local::now();
    let list = state.snippets.lock().unwrap();
    let mut hits: Vec<(f32, &Snippet)> = list
        .iter()
        .filter_map(|s| {
            let by_name = matcher::score(&query, &s.name);
            let by_kw = matcher::score(&query, &s.keyword).filter(|_| !s.keyword.is_empty());
            let by_text = s.text.to_lowercase().contains(&query.trim().to_lowercase()).then_some(50.0);
            [by_name, by_kw, by_text].into_iter().flatten().reduce(f32::max).map(|score| (score, s))
        })
        .collect();
    if query.trim().is_empty() {
        hits.sort_by_key(|(_, s)| s.name.to_lowercase());
    } else {
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    }
    hits.into_iter()
        .map(|(_, s)| SnippetView {
            id: s.id.clone(),
            name: s.name.clone(),
            keyword: s.keyword.clone(),
            text: s.text.clone(),
            preview: snippets::expand(&s.text, clip.as_deref(), now).text,
        })
        .collect()
}

#[tauri::command]
fn snippet_save(state: State<Wisp>, snippet: Snippet) -> Result<Snippet, String> {
    let mut s = snippet;
    s.keyword = s.keyword.trim().to_string();
    s.name = s.name.trim().to_string();
    if s.text.trim().is_empty() {
        return Err("A snippet needs some text".into());
    }
    if s.name.is_empty() {
        s.name = s.text.lines().next().unwrap_or("Untitled").chars().take(40).collect();
    }
    {
        let mut list = state.snippets.lock().unwrap();
        if !s.keyword.is_empty() && list.iter().any(|o| o.keyword == s.keyword && o.id != s.id) {
            return Err(format!("“{}” is already another snippet's keyword", s.keyword));
        }
        match list.iter_mut().find(|o| o.id == s.id && !s.id.is_empty()) {
            Some(existing) => *existing = s.clone(),
            None => {
                s.id = format!("s-{:x}", now());
                list.push(s.clone());
            }
        }
    }
    state.save_snippets();
    state.refresh_keywords();
    Ok(s)
}

#[tauri::command]
fn snippet_delete(state: State<Wisp>, id: String) {
    state.snippets.lock().unwrap().retain(|s| s.id != id);
    state.save_snippets();
    state.refresh_keywords();
}

#[tauri::command]
fn snippet_paste(app: AppHandle, state: State<Wisp>, id: String) -> Result<(), String> {
    let text = state.snippets.lock().unwrap().iter().find(|s| s.id == id).map(|s| s.text.clone()).ok_or("Snippet not found")?;
    hide(&app, true);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        insert_snippet(&app, &text, 0);
    });
    Ok(())
}

/// Types a snippet into the frontmost app: deletes the keyword, pastes the expansion
/// through the clipboard, places the caret at `{cursor}` and restores your clipboard.
fn insert_snippet(app: &AppHandle, template: &str, delete: usize) {
    let state = app.state::<Wisp>();
    let exp = snippets::expand(template, platform::clipboard_text().as_deref(), chrono::Local::now());
    platform::post_backspaces(delete);
    if !platform::can_post_events(true) {
        // No permission to paste: leave it on the clipboard so ⌘V still works.
        state.own_change.store(platform::write_clipboard(&Content::Text(exp.text), true), SeqCst);
        return;
    }
    let saved = platform::save_clipboard();
    state.own_change.store(platform::write_clipboard(&Content::Text(exp.text), true), SeqCst);
    std::thread::sleep(Duration::from_millis(30));
    platform::post_paste();
    if exp.cursor_back > 0 {
        std::thread::sleep(Duration::from_millis(40));
        platform::post_left(exp.cursor_back);
    }
    std::thread::sleep(Duration::from_millis(350));
    state.own_change.store(platform::restore_clipboard(saved), SeqCst);
}

/// Starts watching keystrokes for snippet keywords (once; obeys the setting live).
fn start_expander(app: &AppHandle) {
    let state = app.state::<Wisp>();
    if state.expander_started.swap(true, SeqCst) {
        return;
    }
    let (tx, rx) = mpsc::channel::<(usize, String)>();
    let listener_app = app.clone();
    let mut expander = Expander::default();
    platform::start_key_listener(Box::new(move |key| {
        let state = listener_app.state::<Wisp>();
        // Never expand inside Wisp itself (e.g. while typing a keyword in the editor).
        if state.expanding.load(SeqCst) || state.visible.load(SeqCst) || !state.settings.read().unwrap().expand_snippets {
            return;
        }
        let hit = expander.feed(key, &state.keywords.read().unwrap());
        if let Some(hit) = hit {
            state.expanding.store(true, SeqCst);
            let _ = tx.send(hit);
        }
    }));
    let worker_app = app.clone();
    std::thread::spawn(move || {
        for (delete, id) in rx {
            let state = worker_app.state::<Wisp>();
            let text = state.snippets.lock().unwrap().iter().find(|s| s.id == id).map(|s| s.text.clone());
            if let Some(text) = text {
                insert_snippet(&worker_app, &text, delete);
            }
            state.expanding.store(false, SeqCst);
        }
    });
}

// ---------- hotkeys, tray, icons ----------

/// Registers the hotkeys in `s` and returns a message for each one that failed.
fn register_hotkeys(app: &AppHandle, s: &Settings) -> Vec<String> {
    let mut failed = Vec::new();
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    for (combo, mode) in [(&s.hotkey, "main"), (&s.clipboard_hotkey, "clipboard"), (&s.snippets_hotkey, "snippets")] {
        let combo = combo.trim();
        if combo.is_empty() {
            continue;
        }
        let result = combo.parse::<Shortcut>().map_err(|e| e.to_string()).and_then(|sc| {
            shortcuts
                .on_shortcut(sc, move |app, _, event| {
                    if event.state() == ShortcutState::Pressed {
                        summon(app, mode);
                    }
                })
                .map_err(|e| e.to_string())
        });
        if let Err(e) = result {
            eprintln!("wisp: hotkey {combo} is unavailable: {e}");
            failed.push(format!("{combo} can't be used: {e}"));
        }
    }
    failed
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let state = app.state::<Wisp>();
    let expand_on = state.settings.read().unwrap().expand_snippets;
    let pause = CheckMenuItem::with_id(app, "pause", "Pause Clipboard Recording", true, false, None::<&str>)?;
    let expand = CheckMenuItem::with_id(app, "expand", "Expand Snippets While Typing", true, expand_on, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "main", "Open Wisp", true, None::<&str>)?,
            &MenuItem::with_id(app, "clipboard", "Clipboard History", true, None::<&str>)?,
            &MenuItem::with_id(app, "snippets", "Snippets", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &pause,
            &expand,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?,
            &MenuItem::with_id(app, "quit", "Quit Wisp", true, None::<&str>)?,
        ],
    )?;
    *state.menu.lock().unwrap() = Some((pause, expand));
    TrayIconBuilder::with_id("wisp")
        .icon_templated(tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .tooltip("Wisp")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "main" => summon(app, "main"),
            "clipboard" => summon(app, "clipboard"),
            "snippets" => summon(app, "snippets"),
            "pause" => {
                toggle_pause(app);
            }
            "expand" => {
                toggle_expand(app);
            }
            "settings" => open_settings(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

fn sync_menu(state: &Wisp) {
    if let Some((pause, expand)) = &*state.menu.lock().unwrap() {
        let _ = pause.set_checked(state.paused.load(SeqCst));
        let _ = expand.set_checked(state.settings.read().unwrap().expand_snippets);
    }
}

/// `wisp://localhost/icon/<path>` serves a file's Finder icon,
/// `wisp://localhost/clip/<file>` serves a copied image.
fn serve(app: &AppHandle, path: &str) -> Option<Arc<Vec<u8>>> {
    let state = app.state::<Wisp>();
    if let Some(file) = path.strip_prefix("icon/") {
        if let Some(png) = state.icons.lock().unwrap().get(file) {
            return Some(png.clone());
        }
        let (tx, rx) = mpsc::channel();
        let target = file.to_string();
        app.run_on_main_thread(move || {
            let _ = tx.send(platform::icon_png(&target, ICON_PX));
        })
        .ok()?;
        let png = Arc::new(rx.recv_timeout(Duration::from_secs(2)).ok()??);
        state.icons.lock().unwrap().insert(file.to_string(), png.clone());
        return Some(png);
    }
    let name = path.strip_prefix("clip/")?;
    if name.contains('/') || name.contains("..") {
        return None;
    }
    std::fs::read(state.path("clips").join(name)).ok().map(Arc::new)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (b[i], b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("wisp", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = percent_decode(request.uri().path().trim_start_matches('/'));
            std::thread::spawn(move || {
                let response = match serve(&app, &path) {
                    Some(png) => Response::builder()
                        .header("Content-Type", "image/png")
                        .header("Cache-Control", "max-age=86400")
                        .body(png.to_vec()),
                    None => Response::builder().status(404).body(Vec::new()),
                };
                responder.respond(response.expect("valid response"));
            });
        })
        .invoke_handler(tauri::generate_handler![
            search,
            activate,
            present,
            resize,
            dismiss,
            settings_get,
            settings_save,
            open_data_file,
            clips,
            clip_text,
            clip_paste,
            clip_delete,
            snippets,
            snippet_save,
            snippet_delete,
            snippet_paste
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(dir.join("clips"))?;
            let (wisp, first_run) = Wisp::load(dir);
            let settings = wisp.settings.read().unwrap().clone();
            app.manage(wisp);

            let handle = app.handle().clone();
            *app.state::<Wisp>().apps.write().unwrap() = apps::scan();
            register_hotkeys(&handle, &settings);
            build_tray(&handle)?;
            platform::update_if_newer();
            watch(handle.clone());
            if settings.expand_snippets {
                start_expander(&handle);
            }

            if let Some(w) = window(&handle) {
                platform::configure_window(&w);
                let h = handle.clone();
                w.on_window_event(move |event| {
                    if let WindowEvent::Focused(false) = event {
                        hide(&h, false);
                    }
                });
            }
            if first_run {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1200));
                    summon(&handle, "main");
                    std::thread::sleep(Duration::from_millis(400));
                    let _ = handle.emit_to("main", "wisp:toast", "Wisp is ready. Press ⌥Space anytime");
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Wisp");
}
