// Wisp UI: one input, a list, and (in the viewers) a preview pane.
// Everything is keyboard-first; the mouse works too.
(() => {
  'use strict';

  const T = window.__TAURI__;
  const api = T
    ? { invoke: T.core.invoke, listen: T.event.listen, src: (p) => T.core.convertFileSrc(p, 'wisp') }
    : window.WispMock;

  const $ = (s) => document.querySelector(s);
  const app = $('#app'), q = $('#q'), list = $('#list'), pane = $('#pane'), chip = $('#chip'), toastEl = $('#toast');

  const BAR = 70, ROW = 54, VROW = 46, PAD = 6, MAX = 9;
  const VIEWER_H = BAR + 1 + MAX * VROW + PAD * 2;
  const PLACEHOLDER = { main: 'Search apps and commands', clipboard: 'Search clipboard history', snippets: 'Search snippets', settings: 'Changes save as you make them' };

  // ⌘ on macOS. Ctrl elsewhere, so the Linux dev build is usable too.
  const MAC = /Mac/.test(navigator.platform);
  const MOD_KEY = MAC ? 'Meta' : 'Control';
  const mod = (e) => (MAC ? e.metaKey : e.ctrlKey);

  const S = { mode: 'main', items: [], sel: 0, cmd: false, edit: null, seq: 0, height: BAR, presenting: false, armed: null, settings: null };

  // ---------- glyphs ----------

  const PATHS = {
    clipboard: '<rect x="6" y="4.5" width="12" height="16" rx="2.6"/><path d="M9.5 4.5h5v1.8a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1zM9 12h6M9 15.5h4"/>',
    snippet: '<path d="M9 5c-2 0-3 1-3 3v1.6c0 1.2-.8 2.4-2 2.4 1.2 0 2 1.2 2 2.4V16c0 2 1 3 3 3M15 5c2 0 3 1 3 3v1.6c0 1.2.8 2.4 2 2.4-1.2 0-2 1.2-2 2.4V16c0 2-1 3-3 3"/>',
    plus: '<path d="M12 6.5v11M6.5 12h11"/>',
    pause: '<path d="M9.5 7v10M14.5 7v10"/>',
    play: '<path d="M9 7.2v9.6l7.5-4.8z"/>',
    trash: '<path d="M5.5 7.5h13M10 5h4M7.5 7.5l.7 10.4A2 2 0 0 0 10.2 20h3.6a2 2 0 0 0 2-1.9l.7-10.6"/>',
    bolt: '<path d="M13 3.8 6.5 13h5l-1 7.2L17.5 11h-5z"/>',
    power: '<path d="M12 4.5v6.5"/><path d="M7.6 7.3a6.5 6.5 0 1 0 8.8 0"/>',
    gear: '<path d="M5 8.5h8.5M17.5 8.5H19M5 15.5h1.5M10.5 15.5H19"/><circle cx="15.5" cy="8.5" r="2"/><circle cx="8.5" cy="15.5" r="2"/>',
    quit: '<path d="M13.5 5H17a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-3.5M10 8.5 6.5 12l3.5 3.5M6.8 12H15"/>',
    lock: '<rect x="6" y="10.5" width="12" height="9" rx="2.2"/><path d="M8.8 10.5V8.3a3.2 3.2 0 0 1 6.4 0v2.2"/>',
    app: '<rect x="5.5" y="5.5" width="5.5" height="5.5" rx="1.4"/><rect x="13" y="5.5" width="5.5" height="5.5" rx="1.4"/><rect x="5.5" y="13" width="5.5" height="5.5" rx="1.4"/><rect x="13" y="13" width="5.5" height="5.5" rx="1.4"/>',
    text: '<path d="M6.5 7.5h11M6.5 11.5h11M6.5 15.5h7"/>',
    link: '<path d="M10.5 13.5a3.6 3.6 0 0 0 5.1 0l2.4-2.4a3.6 3.6 0 0 0-5.1-5.1l-1 1"/><path d="M13.5 10.5a3.6 3.6 0 0 0-5.1 0L6 12.9A3.6 3.6 0 0 0 11.1 18l1-1"/>',
    image: '<rect x="4.5" y="5.5" width="15" height="13" rx="2.5"/><circle cx="9.3" cy="10" r="1.5"/><path d="m5.5 16.5 4-4 3.2 3.2 2.3-2.3 4 3.6"/>',
    file: '<path d="M7.5 4h6l4 4v11a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1z"/><path d="M13 4v4.5h4.5"/>',
  };
  const FILLED = new Set(['play']);

  const glyph = (name, size = '') =>
    `<div class="tile g-${name} ${size} ${FILLED.has(name) ? 'fill' : ''}"><svg viewBox="0 0 24 24">${PATHS[name] || PATHS.app}</svg></div>`;

  // Broken icon (e.g. no icon on this platform): swap in a neutral tile.
  document.addEventListener('error', (e) => {
    const img = e.target;
    if (img.tagName !== 'IMG' || img.dataset.fallback === undefined) return;
    img.outerHTML = glyph(img.dataset.fallback || 'app', img.classList.contains('xs') ? 'sm' : '');
  }, true);

  const icon = (path, fallback, cls = 'ico') =>
    `<img class="${cls}" src="${api.src('icon/' + path)}" data-fallback="${fallback}" alt="" draggable="false" loading="lazy">`;

  // ---------- helpers ----------

  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const firstLine = (s) => (String(s || '').split('\n').find((l) => l.trim()) || '').trim();
  const base = (p) => p.split('/').filter(Boolean).pop() || p;
  const dir = (p) => p.slice(0, p.length - base(p).length).replace(/\/$/, '') || '/';
  const num = (n) => Number(n).toLocaleString();
  const isUrl = (s) => /^https?:\/\/\S+$/.test(String(s).trim());
  const looksLikeCode = (s) => /[{};=<>]|^\s{2,}\S/m.test(s) && s.split('\n').length > 1;

  function ago(ts) {
    const s = (Date.now() - ts) / 1000, d = new Date(ts), today = new Date();
    if (s < 45) return 'Just now';
    if (s < 3600) return `${Math.round(s / 60)} min ago`;
    if (d.toDateString() === today.toDateString()) return `${Math.round(s / 3600)} h ago`;
    const y = new Date(today); y.setDate(today.getDate() - 1);
    if (d.toDateString() === y.toDateString()) return 'Yesterday';
    return d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
  }
  const when = (ts) => new Date(ts).toLocaleString(undefined, { weekday: 'short', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' });

  const actions = (pairs) =>
    `<div class="actions">${pairs.map(([k, label]) => `<span><kbd class="key">${k}</kbd>${label}</span>`).join('')}</div>`;

  let toastTimer;
  function toast(msg) {
    toastEl.textContent = msg;
    toastEl.classList.add('on');
    app.querySelector('.logo').style.opacity = 0;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      toastEl.classList.remove('on');
      app.querySelector('.logo').style.opacity = '';
    }, 2200);
  }

  // ---------- modes & data ----------

  function setMode(mode, query = '') {
    S.mode = mode;
    S.sel = 0;
    S.edit = null;
    S.armed = null;
    app.classList.toggle('viewer', mode !== 'main');
    app.classList.toggle('main', mode === 'main');
    app.classList.toggle('settings', mode === 'settings');
    q.value = query;
    q.placeholder = PLACEHOLDER[mode];
    q.readOnly = mode === 'settings';
    chip.hidden = mode === 'main';
    chip.innerHTML = { clipboard: `${glyph('clipboard', 'sm')}Clipboard`, snippets: `${glyph('snippet', 'sm')}Snippets`, settings: `${glyph('gear', 'sm')}Settings` }[mode] || '';
    list.scrollTop = 0;
    return refresh();
  }

  async function refresh() {
    const seq = ++S.seq, query = q.value;
    let items = [];
    try {
      if (S.mode === 'main') items = query.trim() ? await api.invoke('search', { query }) : [];
      else if (S.mode === 'settings') S.settings = await api.invoke('settings_get');
      else if (S.mode === 'clipboard') items = await api.invoke('clips', { query });
      else items = await api.invoke('snippets', { query });
    } catch (err) {
      console.error(err);
    }
    if (seq !== S.seq) return; // a newer query already answered
    S.items = items;
    S.sel = Math.max(0, Math.min(S.sel, items.length - 1));
    render();
  }

  // ---------- rendering ----------

  function clipIcon(c) {
    if (c.kind === 'image') return `<img class="thumb" src="${api.src('clip/' + c.image)}" alt="" draggable="false" loading="lazy">`;
    if (c.kind === 'files') return icon(c.files[0], 'file');
    const kind = isUrl(c.text) ? 'link' : 'text';
    return c.app_path ? icon(c.app_path, kind) : glyph(kind);
  }

  function row(it, i) {
    if (S.mode === 'main') {
      const ic = it.icon ? icon(it.icon, 'app') : glyph(it.glyph);
      return `<div class="row" data-i="${i}">${ic}<div class="txt"><div class="t">${esc(it.title)}</div><div class="s">${esc(it.subtitle)}</div></div><kbd class="hint"></kbd></div>`;
    }
    if (S.mode === 'clipboard') {
      const sub = [it.app, ago(it.ts)].filter(Boolean).join(' · ');
      return `<div class="row" data-i="${i}">${clipIcon(it)}<div class="txt"><div class="t">${esc(it.title) || '<span style="opacity:.5">Blank text</span>'}</div><div class="s">${esc(sub)}</div></div><kbd class="hint"></kbd></div>`;
    }
    const kw = it.keyword ? `<span class="kw">${esc(it.keyword)}</span>` : '';
    return `<div class="row" data-i="${i}">${glyph('snippet')}<div class="txt"><div class="t">${esc(it.name)}</div><div class="s">${esc(firstLine(it.preview))}</div></div>${kw}</div>`;
  }

  function emptyList() {
    if (S.mode === 'settings') return '';
    const query = q.value.trim();
    if (S.mode === 'main') return `<div class="empty">No matches for <b>${esc(query)}</b>. Try <b>clip</b> or <b>snip</b>.</div>`;
    if (query) return `<div class="empty">No matches for <b>${esc(query)}</b></div>`;
    return S.mode === 'clipboard'
      ? '<div class="empty">Nothing copied yet. Copy something in any app and it appears here.</div>'
      : '<div class="empty">No snippets yet. Press <b>⌘N</b> to create one.</div>';
  }

  function render() {
    list.innerHTML = S.items.map(row).join('') || emptyList();
    app.classList.toggle('has-body', S.mode !== 'main' || !!q.value.trim());
    fit();
    select(S.sel, true);
  }

  function fit() {
    let h = VIEWER_H;
    if (S.mode === 'main') {
      const n = Math.min(S.items.length, MAX) || (q.value.trim() ? 1 : 0);
      h = n ? BAR + 1 + n * ROW + PAD * 2 : BAR;
    }
    app.style.height = h + 'px';
    if (h !== S.height) {
      S.height = h;
      if (!S.presenting) api.invoke('resize', { height: h });
    }
  }

  const rowHeight = () => (S.mode === 'main' ? ROW : VROW);
  const firstVisible = () => Math.round(list.scrollTop / rowHeight());

  function select(i, force = false) {
    if (!S.items.length) return renderPane();
    i = Math.max(0, Math.min(i, S.items.length - 1));
    if (i === S.sel && !force) return;
    S.sel = i;
    S.armed = null;
    for (const r of list.querySelectorAll('.row.sel')) r.classList.remove('sel');
    const el = list.children[i];
    if (el) {
      el.classList.add('sel');
      const top = el.offsetTop - PAD, rh = rowHeight();
      if (top < list.scrollTop) list.scrollTop = top;
      else if (top + rh > list.scrollTop + MAX * rh) list.scrollTop = top - (MAX - 1) * rh;
    }
    hints();
    renderPane();
  }

  function move(delta) {
    if (S.edit) return;
    const n = S.items.length;
    if (n) select((S.sel + delta + n) % n);
  }

  // ⌘1–⌘9 follow what's visible; the selected row shows ↩. Holding ⌘ reveals the alternative action.
  function hints() {
    const f = firstVisible();
    [...list.children].forEach((r, i) => {
      const h = r.querySelector('.hint');
      if (h) h.textContent = i === S.sel ? (S.cmd && S.mode === 'main' ? '⌘↩' : '↩') : i >= f && i < f + MAX ? `⌘${i - f + 1}` : '';
      if (S.mode === 'main') {
        const it = S.items[i], s = r.querySelector('.s');
        if (it && s) s.textContent = S.cmd && i === S.sel && it.id.startsWith('app:') ? 'Reveal in Finder' : it.subtitle;
      }
    });
  }

  function renderPane() {
    if (S.mode === 'main') return;
    if (S.mode === 'settings') return renderSettings();
    if (S.edit) return renderEditor();
    const it = S.items[S.sel];
    if (!it) {
      pane.innerHTML = `<div class="pane-empty"><div>${app.querySelector('.logo').outerHTML.replace('class="logo"', '')}${S.mode === 'clipboard' ? 'Your copies, kept private on this Mac' : 'Snippets expand anywhere as you type'}</div></div>`;
      return;
    }
    pane.innerHTML = S.mode === 'clipboard' ? clipPane(it) : snippetPane(it);
  }

  function clipPane(c) {
    let body;
    if (c.kind === 'image') body = `<div class="pv-img"><img src="${api.src('clip/' + c.image)}" alt="" draggable="false"></div>`;
    else if (c.kind === 'files')
      body = c.files.map((f) => `<div class="file">${icon(f, 'file')}<div class="txt"><div class="t">${esc(base(f))}</div><div class="s">${esc(dir(f))}</div></div></div>`).join('');
    else body = `<pre class="pv-text ${looksLikeCode(c.text) ? 'code' : ''}">${esc(c.text)}${c.chars > c.text.length ? '…' : ''}</pre>`;
    const meta = [
      c.app && ['Source', `${c.app_path ? icon(c.app_path, 'app', 'ico xs') : ''}${esc(c.app)}`],
      ['Copied', `${esc(when(c.ts))} · ${esc(ago(c.ts))}`],
      c.kind === 'text' && ['Size', `${num(c.chars)} characters · ${num(c.words)} words${c.lines > 1 ? ` · ${num(c.lines)} lines` : ''}`],
      c.kind === 'image' && ['Size', `${c.width} × ${c.height} pixels`],
      c.kind === 'files' && ['Items', `${c.files.length} ${c.files.length === 1 ? 'file' : 'files'}`],
    ].filter(Boolean);
    const acts = [['↩', 'Paste'], ['⌘C', 'Copy']];
    if (c.kind === 'text') acts.push(['⌘S', 'Make Snippet']);
    acts.push(['⌘⌫', 'Delete']);
    return `<div class="pv-body">${body}</div><dl class="meta">${meta.map(([k, v]) => `<dt>${k}</dt><dd>${v}</dd>`).join('')}</dl>${actions(acts)}`;
  }

  const tokens = (text) =>
    esc(text).replace(/\{(cursor|clipboard|date|time|datetime|uuid)(:[^}\n]*)?\}/g, '<span class="tok">$&</span>');

  function snippetPane(s) {
    const meta = s.keyword
      ? `<dt>Keyword</dt><dd>Type&nbsp;<b>${esc(s.keyword)}</b>&nbsp;in any app to expand</dd>`
      : '<dt>Keyword</dt><dd>None. Paste it from here</dd>';
    const preview = s.preview !== s.text ? `<dt>Expands to</dt><dd>${esc(firstLine(s.preview))}</dd>` : '';
    return `<div class="pv-head"><div class="pv-title">${esc(s.name)}</div></div>
      <div class="pv-body"><pre class="pv-text">${tokens(s.text)}</pre></div>
      <dl class="meta">${meta}${preview}</dl>
      ${actions([['↩', 'Paste'], ['⌘E', 'Edit'], ['⌘N', 'New'], ['⌘⌫', 'Delete']])}`;
  }

  // ---------- settings ----------

  // Shortcuts are stored in the global-shortcut syntax (Super+Shift+D) and shown as ⌘⇧D.
  const MODS = { Control: '⌃', Alt: '⌥', Shift: '⇧', Super: '⌘' };
  const KEYS = { Space: 'Space', ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→', Enter: '↩', Backspace: '⌫', Tab: '⇥', Comma: ',', Period: '.', Slash: '/', Semicolon: ';', Quote: "'", Backquote: '`', Minus: '-', Equal: '=', BracketLeft: '[', BracketRight: ']', Backslash: '\\' };
  const pretty = (combo) => (combo ? combo.split('+').map((p) => MODS[p] || KEYS[p] || p).join('') : '');

  function renderSettings() {
    const s = S.settings;
    if (!s) return;
    const key = (name, label) =>
      `<label><span>${label}</span><input class="rec" name="${name}" readonly value="${esc(pretty(s[name]))}" placeholder="None"></label>`;
    pane.innerHTML = `<form class="edit prefs" autocomplete="off">
      <div class="fields">
        ${key('hotkey', 'Launcher')}
        ${key('clipboardHotkey', 'Clipboard history')}
        ${key('snippetsHotkey', 'Snippets')}
        <label><span>Clipboard history keeps</span><input name="historyLimit" type="number" min="10" max="5000" step="10" value="${esc(s.historyLimit)}"></label>
        <label class="check"><input name="expandSnippets" type="checkbox" ${s.expandSnippets ? 'checked' : ''}>Expand snippet keywords as you type</label>
      </div>
      <label class="grow"><span>Never record copies from these apps (bundle IDs, one per line)</span>
        <textarea name="ignoreApps" spellcheck="false">${esc(s.ignoreApps.join('\n'))}</textarea></label>
      <div class="actions"><span>Click a shortcut, then press the keys · <kbd class="key">⌫</kbd> clears it</span>
        <span class="links"><a data-file="snippets.json">snippets.json</a><a data-file="settings.json">settings.json</a></span></div>
    </form>`;
  }

  async function saveSetting(name, value, field) {
    const prev = S.settings;
    S.settings = { ...prev, [name]: value };
    try {
      await api.invoke('settings_save', { settings: S.settings });
      if (field?.classList.contains('rec')) field.value = pretty(value);
      toast('Saved');
    } catch (err) {
      S.settings = prev;
      renderSettings();
      toast(String(err));
    }
  }

  // The shortcut recorder: modifiers plus one key, read from e.code so ⌥D stays D (not ∂).
  pane.addEventListener('keydown', (e) => {
    const el = e.target;
    if (!el.classList?.contains('rec') || e.key === 'Tab') return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') return el.blur();
    const mods = [e.ctrlKey && 'Control', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super'].filter(Boolean);
    if ((e.key === 'Backspace' || e.key === 'Delete') && !mods.length) return saveSetting(el.name, '', el);
    if (['Meta', 'Alt', 'Control', 'Shift', 'CapsLock', 'Fn'].includes(e.key)) return;
    if (!mods.length && !/^F\d+$/.test(e.code)) return toast('Hold ⌘, ⌥, ⌃ or ⇧ with the key');
    saveSetting(el.name, [...mods, e.code.replace(/^(Key|Digit)/, '')].join('+'), el);
  });

  pane.addEventListener('change', (e) => {
    if (S.mode !== 'settings') return;
    const el = e.target;
    if (el.name === 'historyLimit') saveSetting('historyLimit', Math.min(5000, Math.max(10, Math.round(Number(el.value)) || 300)));
    else if (el.name === 'expandSnippets') saveSetting('expandSnippets', el.checked);
    else if (el.name === 'ignoreApps') saveSetting('ignoreApps', el.value.split('\n').map((x) => x.trim()).filter(Boolean));
  });

  // ---------- snippet editor ----------

  function startEdit(snippet, text = '') {
    if (S.mode !== 'snippets') return;
    S.edit = snippet ? { id: snippet.id, name: snippet.name, keyword: snippet.keyword, text: snippet.text } : { id: '', name: '', keyword: '', text };
    renderPane();
    pane.querySelector(snippet || text ? '[name=text]' : '[name=name]').focus();
  }

  function renderEditor() {
    const e = S.edit;
    pane.innerHTML = `<form class="edit" autocomplete="off">
      <div class="fields">
        <label><span>Name</span><input name="name" value="${esc(e.name)}" placeholder="Email signature"></label>
        <label><span>Keyword</span><input name="keyword" value="${esc(e.keyword)}" placeholder=";sig" spellcheck="false"></label>
      </div>
      <textarea name="text" spellcheck="false" placeholder="The text to paste. Placeholders below are filled in when it expands.">${esc(e.text)}</textarea>
      <div class="tokbar">${['cursor', 'clipboard', 'date', 'time', 'uuid'].map((t) => `<button type="button" data-tok="{${t}}">{${t}}</button>`).join('')}</div>
      ${actions([['⌘S', 'Save'], ['esc', 'Cancel']])}
    </form>`;
  }

  pane.addEventListener('input', (e) => {
    if (S.edit && e.target.name) S.edit[e.target.name] = e.target.value;
  });
  pane.addEventListener('submit', (e) => e.preventDefault());
  pane.addEventListener('click', (e) => {
    const file = e.target.closest('[data-file]');
    if (file) return api.invoke('open_data_file', { name: file.dataset.file });
    const tok = e.target.closest('[data-tok]');
    if (!tok || !S.edit) return;
    const ta = pane.querySelector('textarea');
    const at = ta.selectionStart ?? ta.value.length;
    ta.setRangeText(tok.dataset.tok, at, ta.selectionEnd ?? at, 'end');
    S.edit.text = ta.value;
    ta.focus();
  });

  async function saveEdit() {
    try {
      const saved = await api.invoke('snippet_save', { snippet: S.edit });
      S.edit = null;
      q.focus();
      await refresh();
      const i = S.items.findIndex((s) => s.id === saved.id);
      if (i >= 0) select(i, true);
      toast('Snippet saved');
    } catch (err) {
      toast(String(err));
    }
  }

  function cancelEdit() {
    S.edit = null;
    renderPane();
    q.focus();
  }

  // ---------- actions ----------

  async function act(i, alt) {
    const it = S.items[i];
    if (!it) return;
    try {
      if (S.mode === 'main') {
        const r = await api.invoke('activate', { id: it.id, query: q.value, alt });
        if (!r) return;
        const [kind, value] = [r.slice(0, r.indexOf(':')), r.slice(r.indexOf(':') + 1)];
        if (kind === 'mode' && value === 'new-snippet') {
          await setMode('snippets');
          startEdit(null);
        } else if (kind === 'mode') {
          await setMode(value);
        } else if (kind === 'toast') {
          q.value = '';
          await refresh();
          toast(value);
        }
      } else if (S.mode === 'clipboard') {
        await api.invoke('clip_paste', { id: it.id, paste: !alt });
      } else {
        await api.invoke('snippet_paste', { id: it.id });
      }
    } catch (err) {
      toast(String(err));
    }
  }

  async function deleteSelected() {
    const it = S.items[S.sel];
    if (!it) return;
    if (S.mode === 'clipboard') {
      await api.invoke('clip_delete', { id: it.id });
      return refresh();
    }
    if (S.armed !== it.id) {
      S.armed = it.id;
      return toast(`Press ⌘⌫ again to delete “${it.name}”`);
    }
    await api.invoke('snippet_delete', { id: it.id });
    S.armed = null;
    toast('Snippet deleted');
    refresh();
  }

  async function clipToSnippet() {
    const it = S.items[S.sel];
    if (!it) return;
    if (it.kind !== 'text') return toast('Only text can become a snippet');
    const text = await api.invoke('clip_text', { id: it.id });
    await setMode('snippets');
    startEdit(null, text || '');
  }

  // ---------- input ----------

  q.addEventListener('input', () => {
    if (S.mode === 'main') {
      // Alfred-style keywords: "clip " and "snip " jump straight into a viewer.
      const m = q.value.match(/^(clip|clipboard|snip|snippets)\s+(.*)$/i);
      if (m) return setMode(m[1].toLowerCase().startsWith('clip') ? 'clipboard' : 'snippets', m[2]);
    }
    S.sel = 0;
    list.scrollTop = 0;
    refresh();
  });

  document.addEventListener('keydown', (e) => {
    if (e.isComposing) return;
    const k = e.key, meta = mod(e), ctrl = MAC && e.ctrlKey;
    if (k === MOD_KEY && !S.cmd) {
      S.cmd = true;
      hints();
    }
    if (S.mode === 'settings') {
      if (k === 'Escape') { e.preventDefault(); api.invoke('dismiss'); }
      return;
    }
    if (S.edit) {
      if (k === 'Escape') { e.preventDefault(); cancelEdit(); }
      else if (meta && (k === 's' || k === 'Enter')) { e.preventDefault(); saveEdit(); }
      return;
    }
    if (k === 'ArrowDown' || (ctrl && k === 'n')) { e.preventDefault(); return move(1); }
    if (k === 'ArrowUp' || (ctrl && k === 'p')) { e.preventDefault(); return move(-1); }
    if (k === 'Enter') { e.preventDefault(); return act(S.sel, meta); }
    if (meta && /^[1-9]$/.test(k)) { e.preventDefault(); return act(firstVisible() + Number(k) - 1, false); }
    if (k === 'Escape') {
      e.preventDefault();
      if (q.value) { q.value = ''; S.sel = 0; return refresh(); }
      return api.invoke('dismiss');
    }
    if (k === 'Backspace' && !meta && !q.value && S.mode !== 'main') { e.preventDefault(); return setMode('main'); }
    if (k === 'Tab' && S.mode === 'main') {
      e.preventDefault();
      const it = S.items[S.sel];
      if (it) { q.value = it.title; q.dispatchEvent(new Event('input')); }
      return;
    }
    if (meta && k === ',') { e.preventDefault(); return setMode('settings'); }
    if (S.mode === 'clipboard') {
      const textSelected = q.selectionStart !== q.selectionEnd || String(window.getSelection());
      if (meta && k === 'c' && !textSelected) { e.preventDefault(); return act(S.sel, true); }
      if (meta && k === 's') { e.preventDefault(); return clipToSnippet(); }
    }
    if (S.mode === 'snippets') {
      if (meta && k === 'n') { e.preventDefault(); return startEdit(null); }
      if (meta && k === 'e') { e.preventDefault(); return startEdit(S.items[S.sel]); }
    }
    if (S.mode !== 'main' && meta && k === 'Backspace') { e.preventDefault(); return deleteSelected(); }
  });

  document.addEventListener('keyup', (e) => {
    if (e.key === MOD_KEY) { S.cmd = false; hints(); }
  });
  window.addEventListener('blur', () => { S.cmd = false; });

  list.addEventListener('scroll', hints, { passive: true });
  list.addEventListener('mousemove', (e) => {
    const r = e.target.closest('.row');
    if (r && !S.edit) select(Number(r.dataset.i));
  });
  list.addEventListener('click', (e) => {
    const r = e.target.closest('.row');
    if (!r) return;
    if (S.edit) cancelEdit();
    if (S.mode === 'main') act(Number(r.dataset.i), mod(e));
    else select(Number(r.dataset.i));
  });
  list.addEventListener('dblclick', (e) => {
    const r = e.target.closest('.row');
    if (r && S.mode !== 'main') act(Number(r.dataset.i), false);
  });

  // ---------- backend events ----------

  // The backend asks us to get ready; we render, then ask it to show the window
  // at the right size. No flash of stale content.
  api.listen('wisp:show', async ({ payload }) => {
    S.presenting = true;
    const mode = payload === 'new-snippet' ? 'snippets' : payload;
    if (mode !== 'main' || S.mode !== 'main') await setMode(mode);
    S.presenting = false;
    await api.invoke('present', { height: S.height });
    q.focus();
    q.select();
  });
  api.listen('wisp:hidden', () => setMode('main'));
  api.listen('wisp:clips', () => { if (S.mode === 'clipboard' && !S.edit) refresh(); });
  api.listen('wisp:toast', ({ payload }) => toast(payload));

  setMode('main');
  q.focus();
})();
