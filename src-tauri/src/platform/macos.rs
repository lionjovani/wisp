//! Native macOS glue: NSPasteboard, synthetic key events, a listen-only event tap
//! for snippet expansion, app icons, and window behaviour.

use crate::clipboard::Content;
use crate::snippets::Key;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, AllocAnyThread, ClassType, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
    NSGraphicsContext, NSImageInterpolation, NSPasteboard, NSPasteboardItem, NSPasteboardTypeFileURL,
    NSPasteboardTypePNG, NSPasteboardTypeString, NSPasteboardTypeTIFF, NSPasteboardWriting, NSEvent, NSPanel,
    NSResponder, NSScreen, NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::{kCFRunLoopCommonModes, CFMachPort, CFRetained, CFRunLoop};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventTapOptions,
    CGEventTapPlacement, CGEventTapProxy, CGEventType, CGPreflightListenEventAccess, CGPreflightPostEventAccess,
    CGRequestListenEventAccess, CGRequestPostEventAccess,
};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSObject, NSPoint, NSRect, NSSize, NSString, NSURL};
use std::ffi::c_void;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::NonNull;
use std::time::Duration;
use tauri::{AppHandle, WebviewWindow};

/// Tags our own synthetic key events so the listener can ignore them.
const MAGIC: i64 = 0x5749_5350;
/// Password managers set these to say "don't record me" (see nspasteboard.org).
const PRIVATE_TYPES: [&str; 3] =
    ["org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType", "com.agilebits.onepassword"];

// ---------- pasteboard ----------

pub fn change_count() -> i64 {
    autoreleasepool(|_| NSPasteboard::generalPasteboard().changeCount() as i64)
}

/// Reads what is on the clipboard right now. `None` if empty, private or unsupported.
pub fn read_clipboard() -> Option<Content> {
    autoreleasepool(|_| unsafe {
        let pb = NSPasteboard::generalPasteboard();
        let types: Vec<String> = pb.types()?.iter().map(|t| t.to_string()).collect();
        if types.iter().any(|t| PRIVATE_TYPES.contains(&t.as_str())) {
            return None;
        }
        if types.iter().any(|t| t == "public.file-url") {
            let paths: Vec<String> = pb
                .pasteboardItems()?
                .iter()
                .filter_map(|item| item.stringForType(NSPasteboardTypeFileURL))
                .filter_map(|s| NSURL::URLWithString(&s))
                .filter_map(|url| url.path())
                .map(|p| p.to_string())
                .collect();
            if !paths.is_empty() {
                return Some(Content::Files(paths));
            }
        }
        if let Some(s) = pb.stringForType(NSPasteboardTypeString) {
            let s = s.to_string();
            if !s.trim().is_empty() {
                return Some(Content::Text(s));
            }
        }
        if let Some(png) = pb.dataForType(NSPasteboardTypePNG) {
            let png = png.to_vec();
            if let Some((width, height)) = png_size(&png) {
                return Some(Content::Image { png, width, height });
            }
        }
        let tiff = pb.dataForType(NSPasteboardTypeTIFF)?;
        let rep = NSBitmapImageRep::imageRepWithData(&tiff)?;
        let png = rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())?;
        Some(Content::Image { png: png.to_vec(), width: rep.pixelsWide() as u32, height: rep.pixelsHigh() as u32 })
    })
}

fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    let header = png.get(16..24)?;
    Some((u32::from_be_bytes(header[..4].try_into().ok()?), u32::from_be_bytes(header[4..].try_into().ok()?)))
}

pub fn clipboard_text() -> Option<String> {
    autoreleasepool(|_| unsafe { NSPasteboard::generalPasteboard().stringForType(NSPasteboardTypeString).map(|s| s.to_string()) })
}

/// Puts content on the clipboard. `transient` marks it so clipboard managers
/// (including ours) don't record it. Returns the new change count.
pub fn write_clipboard(content: &Content, transient: bool) -> i64 {
    autoreleasepool(|_| unsafe {
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        match content {
            Content::Text(s) => {
                pb.setString_forType(&NSString::from_str(s), NSPasteboardTypeString);
            }
            Content::Image { png, .. } => {
                let data = NSData::with_bytes(png);
                pb.setData_forType(Some(&data), NSPasteboardTypePNG);
                if let Some(tiff) = NSBitmapImageRep::imageRepWithData(&data).and_then(|r| r.TIFFRepresentation()) {
                    pb.setData_forType(Some(&tiff), NSPasteboardTypeTIFF);
                }
            }
            Content::Files(paths) => {
                let urls: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = paths
                    .iter()
                    .map(|p| ProtocolObject::from_retained(NSURL::fileURLWithPath(&NSString::from_str(p))))
                    .collect();
                pb.writeObjects(&NSArray::from_retained_slice(&urls));
            }
        }
        if transient {
            pb.setData_forType(Some(&NSData::new()), &NSString::from_str("org.nspasteboard.TransientType"));
        }
        pb.changeCount() as i64
    })
}

/// A full copy of the clipboard (every item, every type), so it can be put back.
pub struct Saved(Vec<Vec<(String, Vec<u8>)>>);

pub fn save_clipboard() -> Saved {
    autoreleasepool(|_| {
        let pb = NSPasteboard::generalPasteboard();
        let items = pb.pasteboardItems().map(|a| a.to_vec()).unwrap_or_default();
        Saved(
            items
                .iter()
                .map(|item| {
                    item.types()
                        .iter()
                        .filter_map(|t| item.dataForType(&t).map(|d| (t.to_string(), d.to_vec())))
                        .collect()
                })
                .collect(),
        )
    })
}

pub fn restore_clipboard(saved: Saved) -> i64 {
    autoreleasepool(|_| {
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = saved
            .0
            .iter()
            .map(|types| {
                let item = NSPasteboardItem::new();
                for (t, d) in types {
                    item.setData_forType(&NSData::with_bytes(d), &NSString::from_str(t));
                }
                ProtocolObject::from_retained(item)
            })
            .collect();
        if !items.is_empty() {
            pb.writeObjects(&NSArray::from_retained_slice(&items));
        }
        pb.changeCount() as i64
    })
}

pub struct FrontApp {
    pub name: String,
    pub bundle_id: String,
    pub path: String,
}

pub fn frontmost_app() -> Option<FrontApp> {
    autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Some(FrontApp {
            name: app.localizedName().map(|s| s.to_string()).unwrap_or_default(),
            bundle_id: app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default(),
            path: app.bundleURL().and_then(|u| u.path()).map(|s| s.to_string()).unwrap_or_default(),
        })
    })
}

// ---------- icons ----------

/// Renders the Finder icon of any file or app as a square PNG. Call on the main thread.
pub fn icon_png(path: &str, px: u32) -> Option<Vec<u8>> {
    autoreleasepool(|_| unsafe {
        let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path));
        let side = px as isize;
        let rep = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), side, side, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
        )?;
        let size = NSSize::new(px as f64, px as f64);
        rep.setSize(size);
        let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&ctx));
        ctx.setImageInterpolation(NSImageInterpolation::High);
        image.drawInRect_fromRect_operation_fraction(
            NSRect::new(NSPoint::new(0.0, 0.0), size),
            NSRect::ZERO,
            NSCompositingOperation::Copy,
            1.0,
        );
        NSGraphicsContext::restoreGraphicsState_class();
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()).map(|d| d.to_vec())
    })
}

// ---------- synthetic keys ----------

fn tap_key(code: u16, flags: CGEventFlags) {
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState);
    for down in [true, false] {
        if let Some(ev) = CGEvent::new_keyboard_event(source.as_deref(), code, down) {
            CGEvent::set_flags(Some(&ev), flags);
            CGEvent::set_integer_value_field(Some(&ev), CGEventField::EventSourceUserData, MAGIC);
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&ev));
        }
    }
}

pub fn post_paste() {
    tap_key(9, CGEventFlags::MaskCommand); // kVK_ANSI_V
}

pub fn post_backspaces(n: usize) {
    for _ in 0..n {
        tap_key(51, CGEventFlags::empty()); // kVK_Delete
        std::thread::sleep(Duration::from_millis(2));
    }
}

pub fn post_left(n: usize) {
    for _ in 0..n {
        tap_key(123, CGEventFlags::empty()); // kVK_LeftArrow
    }
}

/// Accessibility permission, needed to send ⌘V to other apps.
pub fn can_post_events(prompt: bool) -> bool {
    CGPreflightPostEventAccess() || (prompt && CGRequestPostEventAccess())
}

// ---------- keystroke listener (snippet auto-expansion) ----------

struct TapCtx {
    on_key: Box<dyn FnMut(Key) + Send>,
    port: Option<CFRetained<CFMachPort>>,
}

unsafe extern "C-unwind" fn on_event(_: CGEventTapProxy, ty: CGEventType, event: NonNull<CGEvent>, info: *mut c_void) -> *mut CGEvent {
    let ctx = unsafe { &mut *(info as *mut TapCtx) };
    if ty == CGEventType::TapDisabledByTimeout || ty == CGEventType::TapDisabledByUserInput {
        if let Some(port) = &ctx.port {
            CGEvent::tap_enable(port, true);
        }
        return event.as_ptr();
    }
    let ev = unsafe { event.as_ref() };
    if ty == CGEventType::LeftMouseDown {
        (ctx.on_key)(Key::Reset);
    } else if ty == CGEventType::KeyDown && CGEvent::integer_value_field(Some(ev), CGEventField::EventSourceUserData) != MAGIC {
        let flags = CGEvent::flags(Some(ev));
        let code = CGEvent::integer_value_field(Some(ev), CGEventField::KeyboardEventKeycode);
        let key = if flags.intersects(CGEventFlags::MaskCommand | CGEventFlags::MaskControl) {
            Key::Reset
        } else if code == 51 {
            Key::Backspace
        } else {
            let mut buf = [0u16; 8];
            let mut len = 0;
            unsafe { CGEvent::keyboard_get_unicode_string(Some(ev), buf.len() as _, &mut len, buf.as_mut_ptr()) };
            let s = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
            if s.is_empty() || s.chars().any(char::is_control) {
                Key::Reset // return, tab, escape, arrows, function keys
            } else {
                Key::Text(s)
            }
        };
        (ctx.on_key)(key);
    }
    event.as_ptr()
}

/// Watches keystrokes system-wide (listen-only: nothing is blocked or changed).
/// Needs Input Monitoring permission; keeps retrying until it is granted.
pub fn start_key_listener(on_key: Box<dyn FnMut(Key) + Send>) {
    std::thread::Builder::new()
        .name("wisp-keys".into())
        .spawn(move || unsafe {
            if !CGPreflightListenEventAccess() {
                CGRequestListenEventAccess();
            }
            let ctx = Box::into_raw(Box::new(TapCtx { on_key, port: None }));
            let mask = (1u64 << CGEventType::KeyDown.0) | (1u64 << CGEventType::LeftMouseDown.0);
            let port = loop {
                if let Some(p) = CGEvent::tap_create(
                    CGEventTapLocation::SessionEventTap,
                    CGEventTapPlacement::HeadInsertEventTap,
                    CGEventTapOptions::ListenOnly,
                    mask,
                    Some(on_event),
                    ctx.cast(),
                ) {
                    break p;
                }
                std::thread::sleep(Duration::from_secs(3));
            };
            let Some(source) = CFMachPort::new_run_loop_source(None, Some(&port), 0) else { return };
            let Some(run_loop) = CFRunLoop::current() else { return };
            run_loop.add_source(Some(&source), kCFRunLoopCommonModes);
            CGEvent::tap_enable(&port, true);
            (*ctx).port = Some(port);
            CFRunLoop::run();
        })
        .expect("spawn key listener");
}

// ---------- app & window ----------

/// Hides Wisp so the app you were using gets focus back (needed before pasting).
pub fn deactivate(app: &AppHandle) {
    let _ = app.run_on_main_thread(|| {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).hide(None);
        }
    });
}

fn with_ns_window(window: &WebviewWindow, f: impl FnOnce(&NSWindow) + Send + 'static) {
    let w = window.clone();
    let _ = window.run_on_main_thread(move || {
        if let Ok(ptr) = w.ns_window() {
            f(unsafe { &*(ptr as *const NSWindow) });
        }
    });
}

// Wisp's window as a non-activating panel, like Spotlight's: it takes the keyboard
// without making Wisp the active app. A plain window opened on the desktop behind
// another app's full-screen Space instead of over it.
define_class!(
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WispPanel"]
    struct WispPanel;

    impl WispPanel {
        // Borderless panels refuse the keyboard by default.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            true
        }
    }
);

/// Float above full-screen apps and follow you to every Space, like Spotlight.
pub fn configure_window(window: &WebviewWindow) {
    with_ns_window(window, |ns| {
        // NSPanel adds no instance variables to NSWindow (456 bytes each on macOS 15),
        // so swapping Tauri's window class for WispPanel leaves Tauri's data intact.
        unsafe { objc2::ffi::object_setClass(ns as *const NSWindow as *mut AnyObject, WispPanel::class()) };
        ns.setStyleMask(ns.styleMask() | NSWindowStyleMask::NonactivatingPanel);
        ns.setHidesOnDeactivate(false);
        ns.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        ns.setLevel(NSStatusWindowLevel);
    });
}

/// Brings the panel up with the keyboard without activating Wisp, so a
/// full-screen app stays on screen behind it.
pub fn show(window: &WebviewWindow) {
    with_ns_window(window, |ns| {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).unhideWithoutActivation();
        }
        ns.orderFrontRegardless();
        ns.makeKeyWindow();
    });
}

/// Horizontally centred, a fifth of the way down the screen under the mouse.
/// Worked out in Cocoa points: Tauri's physical pixels land in the wrong spot
/// when screens have different scale factors (a Retina main screen beside 1x ones).
pub fn place(_app: &AppHandle, window: &WebviewWindow) {
    with_ns_window(window, |ns| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let p = NSEvent::mouseLocation();
        let under_mouse = |s: &NSScreen| {
            let f = s.frame();
            p.x >= f.origin.x && p.x <= f.origin.x + f.size.width && p.y >= f.origin.y && p.y <= f.origin.y + f.size.height
        };
        let Some(screen) = NSScreen::screens(mtm).iter().find(|s| under_mouse(s)).or_else(|| NSScreen::mainScreen(mtm))
        else {
            return;
        };
        let area = screen.visibleFrame();
        let x = area.origin.x + (area.size.width - ns.frame().size.width) / 2.0;
        ns.setFrameTopLeftPoint(NSPoint::new(x, area.origin.y + area.size.height * 0.8));
    });
}

/// Resizes while keeping the top edge still (Cocoa's origin is bottom-left).
pub fn set_height(window: &WebviewWindow, height: f64) {
    with_ns_window(window, move |ns| {
        let mut frame = ns.frame();
        let top = frame.origin.y + frame.size.height;
        frame.size.height = height;
        frame.origin.y = top - height;
        ns.setFrame_display(frame, true);
        ns.invalidateShadow();
    });
}

// ---------- opening things ----------

pub fn open(target: &str) {
    let _ = Command::new("open").arg(target).spawn();
}

pub fn open_app(path: &str) {
    open(path);
}

pub fn reveal(path: &str) {
    let _ = Command::new("open").args(["-R", path]).spawn();
}

pub fn edit_file(path: &str) {
    let _ = Command::new("open").args(["-t", path]).spawn();
}

pub fn open_accessibility_settings() {
    open("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
}

// ---------- launch at login (a per-user LaunchAgent) ----------

fn agent_path() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Library/LaunchAgents/app.wisp.launcher.plist")
}

pub fn launch_at_login() -> bool {
    agent_path().exists()
}

pub fn set_launch_at_login(enabled: bool) -> std::io::Result<()> {
    let path = agent_path();
    if !enabled {
        return std::fs::remove_file(path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) });
    }
    let exe = std::env::current_exe()?;
    let exe = exe.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>app.wisp.launcher</string>
  <key>ProgramArguments</key><array><string>{exe}</string></array>
  <key>RunAtLoad</key><true/>
  <key>ProcessType</key><string>Interactive</string>
</dict></plist>
"#
    );
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, plist)
}

// ---------- updates ----------

/// If GitHub has a newer release than this build, installs it with the one-line
/// installer, which quits Wisp, swaps the app and opens the new one.
pub fn update_if_newer() {
    if cfg!(debug_assertions) {
        return;
    }
    std::thread::spawn(|| {
        // releases/latest redirects to .../releases/tag/vX.Y.Z
        let Ok(out) = Command::new("curl")
            .args(["-fsSLI", "--max-time", "20", "-o", "/dev/null", "-w", "%{url_effective}"])
            .arg("https://github.com/lionjovani/wisp/releases/latest")
            .output()
        else {
            return;
        };
        let url = String::from_utf8_lossy(&out.stdout);
        let Some((_, latest)) = url.rsplit_once("/tag/v") else { return };
        let parse = |v: &str| v.trim().split('.').map(|n| n.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
        if parse(latest) <= parse(env!("CARGO_PKG_VERSION")) {
            return;
        }
        eprintln!("wisp: updating to {latest}");
        // `&` detaches the installer from Wisp: macOS pkill skips its own
        // ancestors, so as Wisp's child it could not stop this copy.
        let _ = Command::new("sh")
            .args(["-c", "curl -fsSL https://raw.githubusercontent.com/lionjovani/wisp/main/install.sh | sh &"])
            .spawn();
    });
}
