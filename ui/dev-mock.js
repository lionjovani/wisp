// Browser preview: open ui/index.html directly to design without building the app.
// Inside the real app (window.__TAURI__ exists) this file does nothing.
(() => {
  if (window.__TAURI__) return;
  document.body.classList.add('mock');

  const now = Date.now(), min = 60e3;
  const apps = ['Safari', 'Mail', 'Messages', 'Music', 'Maps', 'Notes', 'Calendar', 'Finder', 'Slack', 'Spotify',
    'Visual Studio Code', 'System Settings', 'Terminal', 'Figma', 'Xcode', 'Photos', 'Preview', 'Arc', 'Linear',
    'Notion', 'Zoom', 'Reminders', 'Activity Monitor', 'Simulator', 'Screenshot', 'Sublime Text', 'Steam', 'Shortcuts']
    .map((n) => ({ name: n, path: `/${n === 'Finder' ? 'System/Library/CoreServices' : n === 'Terminal' || n === 'Activity Monitor' ? 'System/Applications/Utilities' : 'Applications'}/${n}.app` }));
  const commands = [
    ['clipboard', 'Clipboard History', 'Browse and paste anything you\'ve copied', 'clipboard', ['clip', 'history']],
    ['snippets', 'Snippets', 'Browse, edit and paste your snippets', 'snippet', ['snip']],
    ['new-snippet', 'New Snippet', 'Save text you type often under a keyword', 'plus', []],
    ['pause', 'Pause Clipboard Recording', 'Stop recording copies until you resume or restart Wisp', 'pause', ['private']],
    ['clear', 'Clear Clipboard History', 'Remove every item from the history', 'trash', []],
    ['settings', 'Wisp Settings', 'Hotkeys, history size and ignored apps (settings.json)', 'gear', ['preferences']],
    ['quit', 'Quit Wisp', 'Stop Wisp. Hotkeys and clipboard recording stop too', 'quit', ['exit']],
  ];
  const clip = (id, kind, text, app, ago, extra = {}) => {
    const t = text || '';
    const first = (t.split('\n').find((l) => l.trim()) || '').trim().replace(/\s+/g, ' ');
    return { id, kind, text: t, title: kind === 'image' ? `Image ${extra.width} × ${extra.height}` : kind === 'files' ? `${extra.files.length} files: ${extra.files.map((f) => f.split('/').pop()).join(', ')}` : first,
      chars: [...t].length, words: t.split(/\s+/).filter(Boolean).length, lines: t.split('\n').length,
      image: null, width: 0, height: 0, files: [], app, app_path: app && `/Applications/${app}.app`, ts: now - ago * min, ...extra };
  };
  let clips = [
    clip(1, 'text', 'https://github.com/tauri-apps/tauri/discussions', 'Safari', 0.3),
    clip(2, 'text', 'fn main() {\n    let launcher = Wisp::new();\n    launcher.summon(Mode::Clipboard);\n    println!("{}", launcher);\n}', 'Visual Studio Code', 4),
    clip(3, 'image', '', 'Screenshot', 18, { image: 'shot.png', width: 1440, height: 900 }),
    clip(4, 'text', 'Let\'s move the design review to Thursday at 3pm. I\'ll send an updated invite with the Figma link and the notes from Monday\'s session so everyone can skim them before we meet.', 'Slack', 52),
    clip(5, 'files', '/Users/you/Desktop/Q4 Roadmap.pdf\n/Users/you/Desktop/brand-kit.zip', 'Finder', 95, { files: ['/Users/you/Desktop/Q4 Roadmap.pdf', '/Users/you/Desktop/brand-kit.zip'] }),
    clip(6, 'text', 'brew install --cask wisp', 'Terminal', 160),
    clip(7, 'text', '#FF6A7D', 'Figma', 600),
    clip(8, 'text', 'Order #4417-2286 has shipped and will arrive Friday.', 'Mail', 1500),
  ];
  let snippets = [
    { id: 's-shrug', name: 'Shrug', keyword: ';shrug', text: '¯\\_(ツ)_/¯' },
    { id: 's-date', name: "Today's date", keyword: ';date', text: '{date}' },
    { id: 's-stamp', name: 'Timestamp', keyword: ';now', text: '{date:%Y-%m-%d} {time}' },
    { id: 's-link', name: 'Markdown link', keyword: ';link', text: '[{cursor}]({clipboard})' },
    { id: 's-thanks', name: 'Thanks reply', keyword: ';ty', text: 'Hi,\n\nThanks so much for reaching out. {cursor}\n\nBest,\n' },
    { id: 's-uuid', name: 'New UUID', keyword: ';uuid', text: '{uuid}' },
    { id: 's-addr', name: 'Office address', keyword: ';addr', text: '1 Infinite Loop\nCupertino, CA 95014' },
  ];

  const score = (q, name) => {
    q = q.trim().toLowerCase(); const n = name.toLowerCase();
    if (!q) return 0;
    if (n === q) return 1000;
    if (n.startsWith(q)) return 900 - n.length / 2;
    const words = n.split(/[^a-z0-9]+/);
    if (words.some((w) => w.startsWith(q))) return 800 - n.length / 2;
    if (words.map((w) => w[0]).join('').startsWith(q.replace(/\s/g, '')) && q.length > 1) return 700;
    if (n.includes(q)) return 600 - n.indexOf(q);
    return null;
  };
  const d = new Date();
  const pad = (x) => String(x).padStart(2, '0');
  const expand = (t) => t
    .replace('{date:%Y-%m-%d}', `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`)
    .replace('{date}', d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' }))
    .replace('{time}', `${pad(d.getHours())}:${pad(d.getMinutes())}`)
    .replace('{clipboard}', clips[0].text).replace('{cursor}', '').replace('{uuid}', '9F1C2B7E-4D0A-4C8E-B1F3-6A2D9E5C7B40');

  let settings = { hotkey: 'Super+D', clipboardHotkey: 'Super+E', snippetsHotkey: '', historyLimit: 300, expandSnippets: true, ignoreApps: ['com.1password.1password', 'com.bitwarden.desktop', 'com.apple.Passwords'] };

  const handlers = {
    settings_get: () => settings,
    settings_save: ({ settings: s }) => { settings = s; },
    search: ({ query }) => {
      const out = [];
      for (const a of apps) { const s = score(query, a.name); if (s != null) out.push([s, { id: 'app:' + a.path, title: a.name, subtitle: a.path, icon: a.path }]); }
      if (query.trim().length >= 2) for (const [id, title, subtitle, glyph, al] of commands) {
        const s = Math.max(...[title, ...al].map((n) => score(query, n) ?? -1));
        if (s >= 0) out.push([s, { id: 'cmd:' + id, title, subtitle, glyph }]);
      }
      return out.sort((a, b) => b[0] - a[0]).map((x) => x[1]);
    },
    activate: ({ id }) => {
      if (id === 'cmd:clipboard') return 'mode:clipboard';
      if (id === 'cmd:snippets') return 'mode:snippets';
      if (id === 'cmd:new-snippet') return 'mode:new-snippet';
      if (id === 'cmd:settings') return 'mode:settings';
      if (id === 'cmd:pause') return 'toast:Clipboard recording paused';
      return null;
    },
    clips: ({ query }) => clips.filter((c) => query.toLowerCase().split(/\s+/).every((t) => `${c.text} ${c.app}`.toLowerCase().includes(t))),
    clip_text: ({ id }) => clips.find((c) => c.id === id)?.text,
    clip_delete: ({ id }) => { clips = clips.filter((c) => c.id !== id); },
    snippets: ({ query }) => snippets
      .filter((s) => !query.trim() || score(query, s.name) != null || score(query, s.keyword) != null)
      .sort((a, b) => a.name.localeCompare(b.name))
      .map((s) => ({ ...s, preview: expand(s.text) })),
    snippet_save: ({ snippet }) => {
      if (!snippet.text.trim()) throw 'A snippet needs some text';
      const s = { ...snippet, id: snippet.id || 's-' + Date.now() };
      snippets = snippets.filter((x) => x.id !== s.id).concat(s);
      return s;
    },
    snippet_delete: ({ id }) => { snippets = snippets.filter((s) => s.id !== id); },
  };

  // Stand-in app icons: a soft squircle with the app's initial.
  const hue = (s) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
  const tileSvg = (name) => {
    const h = hue(name);
    return 'data:image/svg+xml,' + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 80"><defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="hsl(${h},78%,64%)"/><stop offset="1" stop-color="hsl(${(h + 25) % 360},72%,48%)"/></linearGradient></defs><rect x="6" y="6" width="68" height="68" rx="16" fill="url(#g)"/><text x="40" y="51" font-family="-apple-system,Helvetica,Arial" font-size="30" font-weight="600" fill="#fff" text-anchor="middle">${name[0].toUpperCase()}</text></svg>`);
  };
  const shot = 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1440 900"><defs><linearGradient id="a" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#7b8cff"/><stop offset="1" stop-color="#ff8db4"/></linearGradient></defs><rect width="1440" height="900" fill="url(#a)"/><rect x="120" y="110" width="1200" height="680" rx="28" fill="#fff" opacity=".92"/><rect x="180" y="190" width="460" height="44" rx="10" fill="#1d1d1f" opacity=".85"/><rect x="180" y="270" width="1060" height="22" rx="8" fill="#1d1d1f" opacity=".18"/><rect x="180" y="314" width="980" height="22" rx="8" fill="#1d1d1f" opacity=".18"/><rect x="180" y="400" width="500" height="300" rx="20" fill="#7b8cff" opacity=".35"/><rect x="740" y="400" width="500" height="300" rx="20" fill="#ff8db4" opacity=".35"/></svg>');

  const listeners = {};
  window.WispMock = {
    invoke: async (cmd, args = {}) => {
      if (handlers[cmd]) return handlers[cmd](args);
      return null; // resize, present, dismiss, paste…: nothing to do in a browser
    },
    listen: async (event, cb) => { (listeners[event] ||= []).push(cb); },
    emit: (event, payload) => (listeners[event] || []).forEach((cb) => cb({ payload })),
    src: (p) => {
      if (p.startsWith('clip/')) return shot;
      const name = p.split('/').filter(Boolean).pop().replace(/\.app$/, '');
      return /\.(pdf|zip)$/.test(name) ? 'data:,' : tileSvg(name);
    },
  };

  // Open a mode straight away for design work: index.html#settings, #clipboard, #snippets.
  if (location.hash) addEventListener('load', () => setTimeout(() => window.WispMock.emit('wisp:show', location.hash.slice(1)), 50));
})();
