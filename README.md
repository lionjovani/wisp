# Wisp

A tiny, keyboard-first launcher for macOS. It does three things and nothing else:
**launch apps**, **clipboard history** and **snippets**. Rust underneath, about 3,000 lines in all.

Press **⌥Space**, type, press **↩**.

```sh
curl -fsSL https://raw.githubusercontent.com/lionjovani/wisp/main/install.sh | sh
```

Wisp also updates itself: each time it starts, it installs the latest release if there's a newer one. It's a universal app for Apple Silicon and Intel Macs, macOS 12 or later. You can also [download the .dmg](https://github.com/lionjovani/wisp/releases/latest).

![Launcher](docs/launcher.png)

| Clipboard history | Snippets |
|---|---|
| ![Clipboard](docs/clipboard.png) | ![Snippets](docs/snippets.png) |

## What it does

**Launcher (⌥Space).** Finds apps in `/Applications`, `/System/Applications`, `~/Applications` and one level of sub-folders, ranked the way you'd expect:
exact match, then prefix (`saf`), word start (`code`), initials (`vsc` → Visual Studio Code), substring, then fuzzy.
It **learns**: whatever you pick for a query comes first the next time you type that query.

- `↩` open · `⌘↩` reveal in Finder (hold `⌘` and the subtitle tells you) · `⌘1`–`⌘9` open the n-th row
- `Tab` completes the selected name · `Esc` clears, then closes
- Type `clip ` or `snip ` (with a space) to jump straight into a viewer

**Clipboard history (⌥⌘C, or type `clip`).** Text, images and files you copy, newest first, with a preview pane showing the source app, the time and the size.

- `↩` paste into the app you were using · `⌘C` copy only · `⌘S` turn it into a snippet · `⌘⌫` delete
- Copies from password managers (1Password, Bitwarden, Keychain, Passwords) and anything marked *concealed* are **never recorded**
- `Pause Clipboard Recording` from the launcher or the menu bar; `Clear Clipboard History` wipes it

**Snippets (type `snip`).** Text you type often, saved under a keyword. Type the keyword **in any app** and it expands in place, and your clipboard is put back afterwards.

- `↩` paste · `⌘N` new · `⌘E` edit · `⌘⌫` twice to delete · `⌘S` save while editing
- Placeholders: `{cursor}` (the caret lands here), `{clipboard}`, `{date}`, `{time}`, `{datetime}`, `{date:%Y-%m-%d}` (any [strftime](https://docs.rs/chrono/latest/chrono/format/strftime/index.html) format), `{uuid}`
- Ships with a few to try: `;shrug`, `;date`, `;now`, `;link`, `;ty`, `;uuid`

**Commands.** Type to find them: Clipboard History, Snippets, New Snippet, Pause/Resume Clipboard Recording, Clear Clipboard History,
Turn Snippet Expansion On/Off, Open at Login, Wisp Settings, Quit Wisp. They're also in the menu-bar flame.

## Build it yourself

You need macOS 12 or later, Xcode Command Line Tools (`xcode-select --install`), [Rust](https://rustup.rs) and Node.js. Node is only used for the Tauri CLI that bundles the `.app`.

```sh
npm install
npm run build        # → src-tauri/target/release/bundle/macos/Wisp.app (+ a .dmg)
```

Drag `Wisp.app` to `/Applications` and open it. While developing, `npm run dev` runs it straight from source.
No Node? `cargo install tauri-cli --version "^2"`, then run `cargo tauri build` inside `src-tauri/`.

Releases are built by [GitHub Actions](.github/workflows/release.yml) whenever a `v*` tag is pushed.

### First launch: two permissions

| Permission | Why | When it's asked |
|---|---|---|
| **Accessibility** | sends `⌘V` so `↩` pastes into your app | the first time you paste |
| **Input Monitoring** | watches for snippet keywords as you type (listen-only: nothing is changed or blocked) | at launch, while snippet expansion is on |

Turn snippet expansion off and Wisp never asks for Input Monitoring. Without Accessibility, `↩` still copies, so `⌘V` works.

Wisp is not notarized. The one-line install needs nothing extra. A `.dmg` downloaded in a browser has to be allowed once, in *System Settings › Privacy & Security › Open Anyway*.
Releases are signed with Wisp's own certificate (self-signed, so still not notarized), which lets both permissions carry over to each update. A copy you build yourself is ad-hoc signed and counts as a different app: grant the permissions again, or remove Wisp in *System Settings › Privacy & Security › Accessibility* and add it back if pasting stops working.

## Settings

`Wisp Settings` (or `⌘,` in the launcher) opens the settings view: click a shortcut and press the keys you want, and every change saves as you make it. The same settings live in `~/Library/Application Support/app.wisp.launcher/settings.json` if you'd rather edit the file; Wisp applies changes as soon as you save it.

```json
{
  "hotkey": "Alt+Space",
  "clipboardHotkey": "Alt+Super+C",
  "snippetsHotkey": "",
  "historyLimit": 300,
  "expandSnippets": true,
  "ignoreApps": ["com.1password.1password", "com.bitwarden.desktop", "com.apple.Passwords"]
}
```

Hotkeys use `Alt` (⌥), `Super` (⌘), `Control` and `Shift`, for example `Super+Shift+Space`. An empty string turns that hotkey off.

Snippets live in `snippets.json` in the same folder. `Edit Snippets File` opens it, and Wisp reloads it whenever you save. Only `keyword` and `text` are required:

```json
[
  { "keyword": "gs", "text": "git status" },
  { "name": "Signature", "keyword": ";sig", "text": "Best,\n{cursor}" }
]
```
History, snippets and what Wisp has learned live in the same folder (`clipboard.json`, `snippets.json`, `knowledge.json`, `clips/`). They're plain files that never leave your Mac.

## How it's built

```
ui/                    plain HTML/CSS/JS, no build step
  app.js               modes, keyboard handling, rendering
  style.css            the look; light and dark follow macOS
  dev-mock.js          fake backend, so ui/index.html opens in a browser for design work
src-tauri/src/
  main.rs              state, commands, hotkeys, menu bar, clipboard watcher, snippet expansion
  matcher.rs           ranking (exact › prefix › word › initials › substring › fuzzy)
  knowledge.rs         learns which result you pick for a query
  clipboard.rs         history: de-duplicates, caps, searches
  snippets.rs          placeholder expansion + keystroke buffer for keywords
  apps.rs              finds .app bundles
  store.rs             settings + atomic JSON files
  platform/macos.rs    NSPasteboard, ⌘V via CGEvent, listen-only event tap, Finder icons, window level
  platform/other.rs    stand-ins so it builds and runs on Linux for development
```

A few details:

- **No flicker.** A hotkey asks the UI to render first. The UI reports its height, and only then does the window appear, already the right size.
- **Feels native.** The window uses `NSVisualEffectView` vibrancy, floats over full-screen apps and follows you across Spaces. It grows downwards from a fixed top edge, like Alfred, and hides when you click away.
- **App icons** are the real Finder icons, rendered by `NSWorkspace` and served to the UI through a small `wisp://` protocol.
- **Snippet expansion** watches keystrokes through a listen-only `CGEventTap`. It ignores its own synthetic keys, and it never fires while Wisp's window is open.

Tests cover ranking, placeholders, keyword detection, history and settings: `cd src-tauri && cargo test`.

## License

MIT
