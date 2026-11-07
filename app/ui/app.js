// DVDBurner frontend glue.
//
// Inside Tauri, `window.__TAURI__` is available (withGlobalTauri) and calls go
// to the Rust commands in app/src-tauri. In a plain browser (launch.json
// "ui-mockup" preview) we fall back to mock data so the UI stays testable.
'use strict';

const tauri = window.__TAURI__;
const IS_TAURI = !!(tauri && tauri.core);

const $ = id => document.getElementById(id);

// ------------------------------------------------------------- event bus

const bus = {};
function listen(name, cb) {
  if (IS_TAURI) return tauri.event.listen(name, e => cb(e.payload));
  (bus[name] = bus[name] || []).push(cb);
  return Promise.resolve();
}
function mockEmit(name, payload) {
  (bus[name] || []).forEach(cb => cb(payload));
}

// ------------------------------------------------------------------ mock

const MOCK_VIDEOS = {
  'Ferien Tessin – Tag 1.mp4': { w: 1920, h: 1080, fps: 29.97, codec: 'h264', audio: true, shape: 'wide', dur: 2533, date: '2025-07-14T10:22' },
  'Lido Locarno (Handy).mov': { w: 1080, h: 1920, fps: 30, codec: 'hevc', audio: false, shape: 'portrait', dur: 227, date: '2025-07-15T15:03' },
  'Hochzeit 1998 (digitalisiert).avi': { w: 720, h: 576, fps: 25, codec: 'dvvideo', audio: true, shape: 'standard', dur: 4325, date: null },
  'Ferien Tessin – Tag 2.mp4': { w: 1920, h: 1080, fps: 25, codec: 'h264', audio: true, shape: 'wide', dur: 1810, date: '2025-07-13T09:10' },
};

const MOCK_THEMES = [
  ['classic', 'Klassisch', 'Schlicht: Verlauf, Systemschrift', '#26093f', '#ffffff'],
  ['outrun', 'Neon-Highway', 'Synthwave der 80er: Raster, gestreifte Sonne, Neon', '#2a0838', '#ff2fb9'],
  ['vhs', 'VHS-Rekorder', 'Blauer Videorekorder-Bildschirm mit Bildschirmanzeige', '#1030c8', '#ffffff'],
  ['arcade', 'Arcade', 'Spielhalle: Pixelschrift, Sternenhimmel, Highscore-Tafel', '#000000', '#ffe600'],
  ['memphis', 'Memphis', 'Bunte Muster der 80er: Punkte, Zickzack, Pastell', '#fff3e0', '#ff3e8a'],
  ['sunset', 'Sunset Beach', 'Sonnenuntergang am Meer, geschwungene Leuchtschrift', '#ff8a6b', '#ffffff'],
  ['videotext', 'Videotext', 'Teletext-Seite: schwarzer Grund, Blockfarben, Farbtasten', '#000000', '#00ffff'],
  ['chrome', 'Chrom & Laser', 'Actionfilm-Look: Chromschrift, Laserstrahlen, Sterne', '#0a1a4a', '#e8eef8'],
  ['rave', 'Rave 90', '90er-Party: Neongrün, Warnstreifen, Filzstift', '#000000', '#39ff14'],
  ['cartoon', 'Cartoon-Samstag', 'Samstagmorgen-Trickfilm: Schleim, Orange, Comicschrift', '#ff8a00', '#ffffff'],
  ['camcorder', 'Camcorder', 'Sucher einer Videokamera: REC, Akku, Fokusrahmen', '#2a2a2e', '#ffffff'],
];

let mockCancel = false;
const MOCK = {
  list_drives: () => [
    {
      id: 'mock-1', name: 'ThinkPad Ultraslim DVD', letter: 'D:',
      media: { kind: 'DVD-RW', status: 'überschreibbar', blank: false, writable: true, rewritable: true,
               overwritable: true, totalBytes: 4_700_372_992, freeBytes: 4_700_372_992 },
    },
    { id: 'mock-2', name: 'ASUS BW-16D1HT', letter: 'E:', media: null },
  ],
  doctor: () => [
    { name: 'ffmpeg', required: true, path: 'C:\\ffmpeg\\bin\\ffmpeg.exe' },
    { name: 'ffprobe', required: true, path: 'C:\\ffmpeg\\bin\\ffprobe.exe' },
    { name: 'dvdauthor', required: true, path: 'tools\\dvdstyler\\dvdauthor.exe' },
    { name: 'spumux', required: true, path: 'tools\\dvdstyler\\spumux.exe' },
    { name: 'tsMuxeR', required: true, path: null },
    { name: 'xorriso', required: false, path: null },
  ],
  initial_inputs: () => [],
  pick_videos: () => Object.keys(MOCK_VIDEOS).map(n => 'C:\\Videos\\' + n),
  pick_files: ({ folders, extensions }) => extensions && extensions.includes('jpg') ? ['C:\\Bilder\\Strand.jpg']
    : extensions ? ['C:\\Users\\Demo\\Videos\\Ferien.iso']
    : folders ? ['C:\\Bilder\\2025'] : ['C:\\Dokumente\\Steuern 2024.pdf', 'C:\\Dokumente\\Lebenslauf.docx'],
  expand_inputs: ({ paths }) => paths,
  analyze_video: ({ path }) => {
    const name = path.split(/[\\/]/).pop();
    const v = MOCK_VIDEOS[name];
    if (!v) throw 'Keine Videospur gefunden';
    return {
      path, name, durationS: v.dur, width: v.w, height: v.h, fps: v.fps, codec: v.codec,
      hasAudio: v.audio, shape: v.shape,
      dateMs: v.date ? Date.parse(v.date) : Date.parse('2024-01-01'), dateFromFile: !v.date,
    };
  },
  thumbnail: () => { throw 'kein Vorschaubild im Browser'; },
  menu_themes: () => MOCK_THEMES.map(([id, name, description]) => ({ id, name, description })),
  menu_preview: ({ theme, title, paths, names, page }) => {
    const [, name, , bg, fg] = MOCK_THEMES.find(t => t[0] === theme) || MOCK_THEMES[0];
    const esc = s => s.replace(/[<&>]/g, '');
    const first = Math.min(page || 0, Math.max(0, Math.ceil(paths.length / 8) - 1)) * 8;
    const label = i => (names && names[i] && names[i].trim()) || paths[i].split(/[\\/]/).pop().replace(/\.\w+$/, '').replace(/_/g, ' ');
    const rows = ['» Alle abspielen', ...paths.slice(first, first + 8).map((p, i) => `${first + i + 1}  ${label(first + i)}`)]
      .map((r, i) => `<text x="90" y="${150 + i * 38}" font-size="24" fill="${fg}">${esc(r)}</text>`).join('');
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 768 576"><rect width="768" height="576" fill="${bg}"/>`
      + `<text x="384" y="80" font-size="40" text-anchor="middle" fill="${fg}" font-family="sans-serif">${esc(title)}</text>`
      + `<rect x="56" y="112" width="656" height="${22 + rows.length * 38}" fill="black" fill-opacity="0.4"/>`
      + `<g font-family="sans-serif">${rows}</g><text x="384" y="560" font-size="18" text-anchor="middle" fill="${fg}">${esc(name)} (Mock)</text></svg>`;
    return 'data:image/svg+xml,' + encodeURIComponent(svg);
  },
  inspect_entry: ({ path }) => {
    const name = path.split(/[\\/]/).pop();
    const isDir = !/\.\w+$/.test(name);
    const bytes = /\.iso$/i.test(name) ? 4_210_000_000 : isDir ? 1_830_000_000 : 2_400_000;
    return { path, name, isDir, bytes, files: isDir ? 812 : 1, dirs: isDir ? 14 : 0 };
  },
  bluray_summary: ({ paths, media }) => {
    const infos = paths.map(p => state.bluray.items.find(t => t.path === p)).filter(t => t && t.info).map(t => t.info);
    const total = infos.reduce((s, i) => s + i.durationS, 0);
    const cap = CAPACITY[media];
    const kb = cap * 0.92 * 8 / Math.max(total, 1) / 1000 - 320;
    const kbps = total === 0 ? 18000 : kb < 4000 ? null : Math.min(18000, Math.floor(kb));
    const used = (kbps ? total * (kbps + 320) : total * 4320) * 125 / 0.92 / cap;
    const q = !kbps ? 'passt nicht' : kbps >= 14000 ? 'sehr gut' : kbps >= 9000 ? 'gut' : 'mittel';
    return { titles: infos.length, totalS: total, aspect: '1080i 50 (25p)', videoKbps: kbps, fits: !!kbps, usedFraction: used, quality: q, capacityBytes: cap };
  },
  dvd_summary: ({ paths, media, aspect }) => {
    const infos = paths.map(p => state.dvd.items.find(t => t.path === p)).filter(t => t && t.info).map(t => t.info);
    const total = infos.reduce((s, i) => s + i.durationS, 0);
    const cap = CAPACITY[media];
    const kb = cap * 0.96 * 8 / Math.max(total, 1) / 1000 - 192;
    const kbps = total === 0 ? 8000 : kb < 2000 ? null : Math.min(8000, Math.floor(kb));
    const wide = infos.filter(i => i.shape === 'wide').reduce((s, i) => s + i.durationS, 0);
    const used = (kbps ? total * (kbps + 192) : total * 2192) * 125 / 0.96 / cap;
    const q = !kbps ? 'passt nicht' : kbps >= 6000 ? 'sehr gut' : kbps >= 4500 ? 'gut'
      : kbps >= 3000 ? 'mittel – bei viel Bewegung Artefakte möglich' : 'mässig – DVD-9 oder zwei Discs empfohlen';
    return {
      titles: infos.length, totalS: total, aspect: aspect !== 'auto' ? aspect : wide * 2 >= total ? '16:9' : '4:3',
      videoKbps: kbps, fits: !!kbps, usedFraction: used, quality: q, capacityBytes: cap,
    };
  },
  pick_iso_path: ({ name }) => `C:\\Users\\Demo\\Videos\\${name}.iso`,
  cancel_job: () => { mockCancel = true; },
  reveal: () => {},
  start_job: async ({ req }) => {
    mockCancel = false;
    const titles = req.paths.map((p, i) => `Titel ${i + 1} umwandeln · ${p.split(/[\\/]/).pop()}`);
    const menuSteps = req.menu ? ['Menü Seite 1 zeichnen', 'Menü Seite 1 Tasten markieren', 'Menü Seite 1 Tasten einfügen'] : [];
    const steps = req.kind === 'dvd' ? [...titles, ...menuSteps, 'DVD-Struktur erstellen', 'Image erstellen']
      : req.kind === 'bluray' ? [...titles, 'Blu-ray-Struktur + Image (tsMuxeR)']
      : req.kind === 'erase' ? ['Disc schnell löschen']
      : req.kind === 'iso' ? [] : ['Image erstellen'];
    if (req.burn && req.kind !== 'erase') steps.push('Brennen');
    mockEmit('job-event', { type: 'plan', steps });
    const sleep = ms => new Promise(r => setTimeout(r, ms));
    for (let i = 0; i < steps.length; i++) {
      mockEmit('job-event', { type: 'step', index: i });
      for (let f = 0; f <= 1.0001; f += 0.1) {
        if (mockCancel && !uncancellable(steps[i])) throw 'Abgebrochen.';
        await sleep(120);
        mockEmit('job-event', { type: 'progress', fraction: Math.min(1, f), detail: steps[i] === 'Brennen' ? 'Schreiben' : null, remainingS: null });
      }
    }
    return { iso: req.isoPath, isoBytes: 4_210_000_000, burned: !!req.burn, seconds: 754 };
  },
};

function invoke(cmd, args = {}) {
  if (IS_TAURI) return tauri.core.invoke(cmd, args);
  if (cmd === 'start_job') return MOCK.start_job(args);
  return new Promise((res, rej) => setTimeout(() => {
    try { res(MOCK[cmd](args)); } catch (e) { rej(e); }
  }, cmd === 'analyze_video' ? 300 + Math.random() * 500 : cmd === 'menu_preview' ? 400 : 120));
}

// --------------------------------------------------------------- helpers

const CAPACITY = { cd: 703_000_000, dvd5: 4_700_000_000, dvd9: 8_540_000_000, bd25: 25_025_000_000, bd50: 50_050_000_000 };
const MEDIA_NAMES = { cd: 'CD', dvd5: 'DVD-5', dvd9: 'DVD-9', bd25: 'BD-25', bd50: 'BD-50' };
const ALL_MEDIA = [['cd', 'CD · 700 MB'], ['dvd5', 'DVD-5 · 4.7 GB'], ['dvd9', 'DVD-9 · 8.5 GB'], ['bd25', 'BD-25 · 25 GB'], ['bd50', 'BD-50 · 50 GB']];
const MEDIA_OPTIONS = {
  dvd: [['dvd5', 'DVD-5 · 4.7 GB'], ['dvd9', 'DVD-9 · 8.5 GB']],
  bluray: [['bd25', 'BD-25 · 25 GB'], ['bd50', 'BD-50 · 50 GB']],
  data: ALL_MEDIA,
  iso: ALL_MEDIA,
};
/** Tools each tab needs (names as reported by `doctor`). */
const TAB_TOOLS = { dvd: ['ffmpeg', 'ffprobe', 'dvdauthor'], bluray: ['ffmpeg', 'ffprobe', 'tsMuxeR'], data: [], iso: [] };
const isVideoTab = () => state.tab === 'dvd' || state.tab === 'bluray';
const tabTools = () => (TAB_TOOLS[state.tab] || []).concat(state.tab === 'dvd' && state.dvd.menu.on ? ['spumux'] : []);
/** Steps that must not be interrupted. */
const uncancellable = step => step === 'Brennen' || /löschen/i.test(step || '');

function formatGB(bytes) {
  return (bytes / 1e9).toLocaleString('de-CH', { maximumFractionDigits: 1 }) + ' GB';
}

function formatSize(bytes) {
  if (bytes >= 1e9) return (bytes / 1e9).toLocaleString('de-CH', { maximumFractionDigits: 2 }) + ' GB';
  if (bytes >= 1e6) return (bytes / 1e6).toLocaleString('de-CH', { maximumFractionDigits: 1 }) + ' MB';
  return Math.max(1, Math.round(bytes / 1e3)).toLocaleString('de-CH') + ' kB';
}

function hms(sec) {
  sec = Math.round(sec);
  const h = Math.floor(sec / 3600), m = Math.floor(sec / 60) % 60, s = sec % 60;
  return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

function mmss(sec) {
  sec = Math.max(0, Math.round(sec));
  const h = Math.floor(sec / 3600), m = Math.floor(sec / 60) % 60, s = sec % 60;
  return h ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}` : `${m}:${String(s).padStart(2, '0')}`;
}

function setChip(el, color, text, pulse = false) {
  el.className = 'chip ' + color;
  el.innerHTML = '';
  const dot = document.createElement('span');
  dot.className = 'dot' + (pulse ? ' pulse' : '');
  el.append(dot, document.createTextNode(text));
}

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}

const CODECS = { h264: 'H.264', hevc: 'HEVC', mpeg2video: 'MPEG-2', mpeg4: 'MPEG-4', dvvideo: 'DV', vp9: 'VP9', av1: 'AV1', mjpeg: 'MJPEG', prores: 'ProRes' };
const SHAPES = { wide: ['cyan', '16:9'], standard: ['yellow', '4:3'], portrait: ['pink', 'Hochkant'] };

// Simple concurrency limiter for ffprobe / ffmpeg calls.
function limiter(n) {
  let running = 0;
  const queue = [];
  const next = () => {
    if (running >= n || queue.length === 0) return;
    running++;
    const { fn, res, rej } = queue.shift();
    fn().then(res, rej).finally(() => { running--; next(); });
  };
  return fn => new Promise((res, rej) => { queue.push({ fn, res, rej }); next(); });
}
const analyzeQ = limiter(3);
const thumbQ = limiter(2);

// ------------------------------------------------------------------ state

const state = {
  drives: [],
  selectedDrive: null,
  tools: [],
  tab: 'dvd',
  /** Per tab: list items + disc settings. */
  dvd: { items: [], title: '', media: 'dvd5', mediaTouched: false, menu: { on: false, theme: 'outrun', bg: null } },
  data: { items: [], title: '', media: 'dvd5', mediaTouched: false },
  bluray: { items: [], title: '', media: 'bd25', mediaTouched: false },
  iso: { items: [], title: '', media: 'dvd5', mediaTouched: false },
  summary: null,
  /** Running job: { steps, index, stepStart:[], fraction, detail, remainingS, cancelling } */
  job: null,
  /** Last finished job: { ok, text, iso, ... } – shown until something changes. */
  result: null,
};

const cur = () => state[state.tab] || state.dvd;

// ---------------------------------------------------------------- drives

function driveLabel(d) {
  return (d.letter ? d.letter + '\\ ' : '') + d.name;
}

function renderDrives() {
  const sel = $('drive');
  sel.innerHTML = '';
  if (state.drives.length === 0) {
    sel.append(new Option('Kein Brenner gefunden', ''));
    sel.disabled = true;
    setChip($('media'), 'red', 'kein Laufwerk');
    return;
  }
  sel.disabled = !!state.job;
  for (const d of state.drives) sel.append(new Option(driveLabel(d), d.id));
  if (!state.drives.some(d => d.id === state.selectedDrive)) state.selectedDrive = state.drives[0].id;
  sel.value = state.selectedDrive;
  renderMedia();
}

function currentDrive() {
  return state.drives.find(x => x.id === state.selectedDrive);
}

function currentMedia() {
  const d = currentDrive();
  return d && d.media;
}

function renderMedia() {
  const chip = $('media');
  const m = currentMedia();
  $('erase').hidden = !(m && m.rewritable && !m.blank) || !!state.job;
  if (!m) {
    setChip(chip, 'dim', 'kein Medium');
    chip.title = 'Rohling einlegen – wird automatisch erkannt';
    return;
  }
  const size = m.blank ? formatGB(m.totalBytes) : formatGB(m.freeBytes) + ' frei';
  const color = !m.writable ? 'red' : m.blank ? 'green' : 'amber';
  setChip(chip, color, `${m.kind} · ${m.status} · ${size}`);
  chip.title = m.rewritable ? 'Wiederbeschreibbar' : '';
}

let loadingDrives = false;
async function refreshDrives() {
  if (loadingDrives || state.job) return; // never poll IMAPI2 while burning
  loadingDrives = true;
  try {
    const drives = await invoke('list_drives');
    const changed = JSON.stringify(drives) !== JSON.stringify(state.drives);
    state.drives = drives;
    if (changed) {
      renderDrives();
      suggestMediaSize();
      renderActions();
    }
  } catch (e) {
    console.error('list_drives', e);
    setChip($('media'), 'red', 'Fehler: ' + String(e).split('\n')[0]);
  } finally {
    loadingDrives = false;
  }
}

$('drive').addEventListener('change', ev => {
  state.selectedDrive = ev.target.value;
  renderMedia();
  suggestMediaSize();
  renderActions();
});

/** Pick the medium size matching the inserted disc, unless the user chose one. */
function suggestMediaSize() {
  const m = currentMedia();
  if (!m) return;
  const k = m.kind.toUpperCase();
  const guess = k.includes('BD') ? (m.totalBytes > 30e9 ? 'bd50' : 'bd25')
    : k.includes('CD') ? 'cd'
    : m.totalBytes > 5e9 || /DL|DUAL/.test(k) ? 'dvd9' : 'dvd5';
  for (const tab of ['dvd', 'bluray', 'data']) {
    const t = state[tab];
    if (t.mediaTouched || !MEDIA_OPTIONS[tab].some(([v]) => v === guess)) continue;
    if (t.media !== guess) {
      t.media = guess;
      if (tab === state.tab) { renderSettings(); updateSummary(); }
    }
  }
}

// ----------------------------------------------------------------- tools

async function refreshTools() {
  const btn = $('tools');
  try {
    const tools = await invoke('doctor');
    state.tools = tools;
    const missing = tools.filter(t => t.required && !t.path);
    btn.title = tools
      .map(t => `${t.path ? '✓' : t.required ? '✗' : '–'} ${t.name}: ${t.path || (t.required ? 'fehlt' : 'optional, nicht gefunden')}`)
      .join('\n') + '\n\nKlicken zum erneuten Prüfen';
    if (missing.length === 0) {
      btn.className = 'chip green';
      btn.textContent = 'Tools OK';
    } else {
      btn.className = 'chip amber';
      btn.textContent = missing.map(t => t.name).join(', ') + ' fehlt';
    }
  } catch (e) {
    console.error('doctor', e);
    btn.className = 'chip red';
    btn.textContent = 'Tools ?';
  }
  renderActions();
}

$('tools').addEventListener('click', refreshTools);

// ---------------------------------------------------------------- about

/** Tiny Markdown subset (headings, paragraphs, tables, **bold**, `code`) as DOM. */
function renderMarkdown(md) {
  const frag = document.createDocumentFragment();
  const inline = (parent, text) => {
    for (const part of text.split(/(\*\*[^*]+\*\*|`[^`]+`)/)) {
      if (!part) continue;
      if (part.startsWith('**')) parent.append(el('strong', null, part.slice(2, -2)));
      else if (part.startsWith('`')) parent.append(el('code', null, part.slice(1, -1)));
      else parent.append(document.createTextNode(part));
    }
    return parent;
  };
  const cells = line => line.replace(/^\||\|$/g, '').split('|').map(c => c.trim());
  const lines = md.split(/\r?\n/);
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const h = /^(#{1,3}) (.*)/.exec(line);
    if (h) {
      frag.append(inline(el('h' + h[1].length), h[2]));
    } else if (line.startsWith('|')) {
      const table = el('table');
      const head = table.createTHead().insertRow();
      for (const c of cells(line)) inline(head.appendChild(el('th')), c);
      const body = table.createTBody();
      for (i += 2; i < lines.length && lines[i].startsWith('|'); i++) {
        const row = body.insertRow();
        for (const c of cells(lines[i])) inline(row.insertCell(), c);
      }
      i--;
      frag.append(table);
    } else if (line.trim()) {
      frag.append(inline(el('p'), line));
    }
  }
  return frag;
}

async function showAboutDoc(doc) {
  document.querySelectorAll('.about-tabs .btn').forEach(b => b.setAttribute('aria-selected', String(b.dataset.doc === doc)));
  const body = $('about-body');
  try {
    const text = await (await fetch(doc)).text();
    body.replaceChildren(doc.endsWith('.md') ? renderMarkdown(text) : el('pre', null, text));
  } catch (e) {
    body.replaceChildren(el('p', 'warn', 'Text konnte nicht geladen werden: ' + e));
  }
  body.scrollTop = 0;
}

$('about').addEventListener('click', async () => {
  let version = '–';
  try {
    version = IS_TAURI ? await tauri.app.getVersion() : '0.1.0 (Vorschau)';
  } catch (e) {
    console.warn('version', e);
  }
  $('about-version').textContent = 'Version ' + version;
  $('about-dlg').showModal();
  showAboutDoc('THIRD_PARTY_NOTICES.md');
});
document.querySelectorAll('.about-tabs .btn').forEach(b => b.addEventListener('click', () => showAboutDoc(b.dataset.doc)));
$('about-close').addEventListener('click', () => $('about-dlg').close());

function toolMissing(name) {
  const t = state.tools.find(x => x.name === name);
  return t && !t.path;
}

// ------------------------------------------------------------------ tabs

const DROP_TEXT = {
  dvd: ['VIDEOS HIERHER ZIEHEN', 'oder klicken zum Auswählen – MP4, MOV, MKV, AVI … auch ganze Ordner'],
  bluray: ['VIDEOS HIERHER ZIEHEN', 'oder klicken zum Auswählen – wird zu 1080 H.264 für Blu-ray-Player'],
  iso: ['ISO-IMAGE HIERHER ZIEHEN', 'oder klicken zum Auswählen – eine fertige .iso-Datei direkt brennen'],
  data: ['DATEIEN & ORDNER HIERHER ZIEHEN', 'oder klicken zum Auswählen – Ordner landen mit ihrem Inhalt auf der Disc'],
};

function switchTab(tab) {
  if (state.job) return;
  state.tab = tab;
  state.result = null;
  document.querySelectorAll('.tab').forEach(o => o.setAttribute('aria-selected', o.dataset.tab === tab));
  document.querySelector('.app').dataset.tab = tab;
  if (DROP_TEXT[tab]) [$('drop-title').textContent, $('drop-hint').textContent] = DROP_TEXT[tab];
  $('tracks').setAttribute('aria-label', isVideoTab()
    ? 'Titel – ziehen zum Umsortieren, Alt+Pfeil verschiebt, Entf entfernt'
    : 'Inhalt der Daten-Disc – Entf entfernt');
  renderSettings();
  renderList();
}

document.querySelectorAll('.tab').forEach(t => t.addEventListener('click', () => switchTab(t.dataset.tab)));

function renderSettings() {
  const t = cur();
  const sel = $('mediasize');
  sel.replaceChildren(...(MEDIA_OPTIONS[state.tab] || MEDIA_OPTIONS.dvd).map(([v, label]) => new Option(label, v)));
  sel.value = t.media;
  $('title').value = t.title;
  $('title-label').textContent = state.tab === 'data' ? 'Disc-Name' : 'Titel';
  $('chapters').options[2].text = state.tab === 'bluray' ? 'nur je Titel' : 'keine';
  $('title').placeholder = state.tab === 'data' ? 'z. B. Fotos 2025' : 'z. B. Ferien 2025';
}

// ---------------------------------------------------------- list (both)

function videoMeta(t) {
  if (t.status === 'pending') return 'wird analysiert …';
  if (t.status === 'error') return t.error;
  const i = t.info;
  const parts = [
    `${i.width}×${i.height}`,
    `${Number(i.fps.toFixed(2))} fps`,
    CODECS[i.codec] || i.codec.toUpperCase(),
    i.hasAudio ? 'Ton' : 'ohne Ton → Stille ergänzt',
  ];
  if (i.dateMs) {
    const d = new Date(i.dateMs).toLocaleDateString('de-CH', { day: '2-digit', month: '2-digit', year: 'numeric' });
    parts.push(i.dateFromFile ? `${d} (Dateidatum)` : d);
  }
  return parts.join(' · ');
}

function entryMeta(t) {
  if (t.status === 'pending') return 'wird gezählt …';
  if (t.status === 'error') return t.error;
  const i = t.info;
  const where = t.path.slice(0, Math.max(0, t.path.length - t.name.length - 1));
  return i.isDir
    ? `Ordner · ${i.files.toLocaleString('de-CH')} Dateien · ${where}`
    : `Datei · ${where}`;
}

function renderItem(t, index) {
  const isDvd = isVideoTab();
  const li = el('li', 'track ' + t.status + (isDvd ? '' : ' static'));
  li.tabIndex = 0;
  li.dataset.path = t.path;
  li.append(el('span', 'no', String(index + 1).padStart(2, '0')));

  const thumb = el('span', 'thumb');
  if (!isDvd) {
    thumb.className = 'thumb icon';
    thumb.textContent = t.info && t.info.isDir ? '▰' : '▤';
  } else if (t.thumb) {
    const img = new Image();
    img.src = t.thumb;
    img.alt = '';
    img.draggable = false;
    thumb.append(img);
  } else if (t.status === 'ok') {
    thumb.className = 'thumb ' + (t.info.shape === 'portrait' ? 'portrait' : t.info.shape === 'standard' ? 'classic' : '');
  }
  li.append(thumb);

  const text = el('span');
  const canRename = state.tab === 'dvd' && !state.job;
  let name;
  if (canRename && state.renaming === t.path) {
    name = el('input', 'input name-edit');
    name.value = state.renameDraft;
    name.placeholder = defaultMenuName(t);
    name.maxLength = 60;
    name.setAttribute('aria-label', 'Name im DVD-Menü');
    name.addEventListener('input', () => { state.renameDraft = name.value; });
    name.addEventListener('keydown', ev => {
      if (ev.key === 'Enter') { ev.preventDefault(); finishRename(true); }
      else if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); finishRename(false); }
    });
    // Re-rendering the list replaces the input; only a real focus loss ends editing.
    name.addEventListener('blur', () => setTimeout(() => {
      if (state.renaming === t.path && !document.activeElement?.classList.contains('name-edit')) finishRename(true);
    }));
  } else {
    name = el('div', 'name', t.label || t.name);
    if (t.label) name.append(el('span', 'orig', t.name));
    name.title = canRename ? `${t.path}\nDoppelklick: Name im DVD-Menü ändern` : t.path;
    if (canRename) name.addEventListener('dblclick', () => startRename(t));
  }
  const meta = el('div', 'meta', isDvd ? videoMeta(t) : entryMeta(t));
  meta.title = meta.textContent;
  text.append(name, meta);
  li.append(text);

  if (t.status === 'ok' && isDvd) {
    const [color, label] = SHAPES[t.info.shape] || SHAPES.wide;
    li.append(el('span', 'chip ' + color, label), el('span', 'dur', hms(t.info.durationS)));
  } else if (t.status === 'ok') {
    li.append(el('span', 'chip ' + (t.info.isDir ? 'cyan' : 'dim'), t.info.isDir ? 'Ordner' : 'Datei'),
      el('span', 'dur', formatSize(t.info.bytes)));
  } else if (t.status === 'error') {
    li.append(el('span', 'chip red', 'Fehler'), el('span', 'dur', '–'));
  } else {
    const c = el('span', 'chip dim');
    c.append(el('span', 'dot pulse'), document.createTextNode(isDvd ? 'ffprobe' : 'zähle'));
    li.append(c, el('span', 'dur', '…'));
  }

  if (canRename) {
    li.classList.add('renamable');
    const rn = el('button', 'rename', '✎');
    rn.type = 'button';
    rn.title = 'Name im DVD-Menü ändern';
    rn.setAttribute('aria-label', `${t.label || t.name} umbenennen`);
    rn.addEventListener('click', () => startRename(t));
    li.append(rn);
  }
  const rm = el('button', 'remove', '×');
  rm.type = 'button';
  rm.title = 'Entfernen';
  rm.setAttribute('aria-label', `${t.name} entfernen`);
  rm.addEventListener('click', () => removeItem(t.path));
  li.append(rm);
  return li;
}

/** Menu text when no own name is set (same rule as the backend). */
function defaultMenuName(t) {
  return t.path.split(/[\\/]/).pop().replace(/\.[^.]*$/, '').replace(/_/g, ' ');
}

function startRename(t) {
  if (state.job) return;
  state.renaming = t.path;
  state.renameDraft = t.label || '';
  renderList();
  const input = $('tracks').querySelector('.name-edit');
  if (input) { input.focus(); input.select(); }
}

function finishRename(save) {
  const path = state.renaming;
  if (!path) return;
  state.renaming = null;
  const t = state.dvd.items.find(x => x.path === path);
  if (t && save) setLabel(t, state.renameDraft);
  renderList();
  const li = [...$('tracks').children].find(x => x.dataset.path === path);
  if (li) li.focus();
}

function setLabel(t, value) {
  const v = value.trim();
  const label = v && v !== defaultMenuName(t) ? v : '';
  if ((t.label || '') === label) return;
  t.label = label;
  touched();
}

function renderList() {
  const list = $('tracks');
  const focused = document.activeElement && document.activeElement.closest && document.activeElement.closest('.track');
  const focusPath = focused && focused.dataset.path;
  list.replaceChildren(...cur().items.map(renderItem));
  const editing = list.querySelector('.name-edit');
  if (editing) {
    editing.focus();
  } else if (focusPath) {
    const again = [...list.children].find(li => li.dataset.path === focusPath);
    if (again) again.focus();
  }
  document.querySelector('.content').classList.toggle('has-tracks', cur().items.length > 0);
  // Titles finished analysing while the menu editor is open.
  if ($('editor').open && $('ed-names').querySelectorAll('input').length !== menuTitles().length) {
    renderEditorNames();
    renderEditor();
  }
  updateSummary();
}

/** Something the job depends on changed: forget the last result. */
function touched() {
  state.result = null;
}

function removeItem(path) {
  if (state.job) return;
  const items = cur().items;
  const i = items.findIndex(t => t.path === path);
  if (i < 0) return;
  items.splice(i, 1);
  touched();
  renderList();
  const rows = $('tracks').children;
  if (rows.length) rows[Math.min(i, rows.length - 1)].focus();
}

function moveItem(from, to) {
  const items = cur().items;
  if (to < 0 || to >= items.length || from === to) return;
  const [t] = items.splice(from, 1);
  items.splice(to, 0, t);
  touched();
  renderList();
}

// ---------------------------------------------------------- video items

function addVideoPaths(list, paths) {
  const known = new Set(list.items.map(t => t.path.toLowerCase()));
  const fresh = [];
  for (const p of paths) {
    if (known.has(p.toLowerCase())) continue;
    known.add(p.toLowerCase());
    const t = { path: p, name: p.split(/[\\/]/).pop(), status: 'pending' };
    list.items.push(t);
    fresh.push(t);
  }
  touched();
  if (cur() === list) renderList();
  for (const t of fresh) analyze(list, t);
}

async function addVideos(paths, list = isVideoTab() ? cur() : state.dvd) {
  if (!paths || paths.length === 0) return;
  try {
    addVideoPaths(list, await invoke('expand_inputs', { paths }));
  } catch (e) {
    console.error('expand_inputs', e);
  }
}

async function analyze(list, t) {
  try {
    const info = await analyzeQ(() => invoke('analyze_video', { path: t.path }));
    if (!list.items.includes(t)) return; // removed meanwhile
    Object.assign(t, { status: 'ok', info, name: info.name || t.name });
    loadThumb(list, t);
  } catch (e) {
    if (!list.items.includes(t)) return;
    t.status = 'error';
    t.error = String(e).split('\n')[0] || 'Analyse fehlgeschlagen';
  }
  if (cur() === list) renderList();
}

async function loadThumb(list, t) {
  try {
    const url = await thumbQ(() => invoke('thumbnail', { path: t.path }));
    if (!list.items.includes(t)) return;
    t.thumb = url;
    if (cur() !== list) return;
    const li = [...$('tracks').children].find(x => x.dataset.path === t.path);
    if (li) li.replaceWith(renderItem(t, list.items.indexOf(t)));
  } catch (e) {
    if (IS_TAURI) console.warn('thumbnail', t.path, e);
  }
}

// ----------------------------------------------------------- data items

function addEntries(paths, list = state.data) {
  if (!paths || paths.length === 0) return;
  const items = list.items;
  const known = new Set(items.map(t => t.path.toLowerCase()));
  for (const p of paths) {
    if (known.has(p.toLowerCase())) continue;
    known.add(p.toLowerCase());
    const t = { path: p, name: p.split(/[\\/]/).filter(Boolean).pop() || p, status: 'pending' };
    items.push(t);
    invoke('inspect_entry', { path: p })
      .then(info => Object.assign(t, { status: 'ok', info, name: info.name }))
      .catch(e => Object.assign(t, { status: 'error', error: String(e).split('\n')[0] }))
      .then(() => { if (list === state.iso) suggestIsoMedia(); })
      .finally(() => { if (cur() === list) renderList(); });
  }
  touched();
  if (cur() === list) renderList();
}

/** ISO tab: exactly one image; pick the smallest medium it fits on. */
function setIso(paths) {
  const iso = (paths || []).find(p => /\.iso$/i.test(p));
  if (!iso) return;
  state.iso.items = [];
  addEntries([iso], state.iso);
}

function suggestIsoMedia() {
  const t = state.iso.items[0];
  if (!t || !t.info || state.iso.mediaTouched) return;
  const fit = ALL_MEDIA.find(([v]) => CAPACITY[v] >= t.info.bytes);
  if (fit) state.iso.media = fit[0];
  if (state.tab === 'iso') renderSettings();
}

/** Two entries with the same name would collide in the disc's root. */
function duplicateNames(items) {
  const seen = new Map();
  const dups = new Set();
  for (const t of items) {
    const k = t.name.toLowerCase();
    if (seen.has(k)) dups.add(t.name);
    seen.set(k, true);
  }
  return [...dups];
}

// ------------------------------------------------------- list controls

const collator = new Intl.Collator('de-CH', { numeric: true, sensitivity: 'base' });
$('sort-name').addEventListener('click', () => {
  cur().items.sort((a, b) => collator.compare(a.name, b.name));
  touched();
  renderList();
});
$('sort-date').addEventListener('click', () => {
  // Unknown dates go to the end, ties by name.
  const key = t => (t.info && t.info.dateMs) || Infinity;
  cur().items.sort((a, b) => key(a) - key(b) || collator.compare(a.name, b.name));
  touched();
  renderList();
});
$('clear').addEventListener('click', () => {
  cur().items = [];
  touched();
  renderList();
});
$('add-files').addEventListener('click', async () => addEntries(await invoke('pick_files', { folders: false, extensions: null })));
$('add-folder').addEventListener('click', async () => addEntries(await invoke('pick_files', { folders: true, extensions: null })));

// Keyboard: Alt+↑/↓ moves (videos), Delete removes, ↑/↓ moves focus.
$('tracks').addEventListener('keydown', ev => {
  const li = ev.target.closest('.track');
  if (!li || state.job || ev.target.closest('input')) return;
  if (ev.key === 'F2' && state.tab === 'dvd') {
    const t = cur().items.find(x => x.path === li.dataset.path);
    if (t) { ev.preventDefault(); startRename(t); }
    return;
  }
  const items = cur().items;
  const i = items.findIndex(t => t.path === li.dataset.path);
  if (ev.altKey && isVideoTab() && (ev.key === 'ArrowUp' || ev.key === 'ArrowDown')) {
    ev.preventDefault();
    moveItem(i, i + (ev.key === 'ArrowUp' ? -1 : 1));
  } else if (ev.key === 'Delete') {
    ev.preventDefault();
    removeItem(li.dataset.path);
  } else if (ev.key === 'ArrowUp' || ev.key === 'ArrowDown') {
    ev.preventDefault();
    const sib = ev.key === 'ArrowUp' ? li.previousElementSibling : li.nextElementSibling;
    if (sib) sib.focus();
  }
});

// Pointer-based reordering of video titles. (HTML5 drag & drop is taken over
// by Tauri's native file drop on Windows, so rows are moved with pointer events.)
$('tracks').addEventListener('pointerdown', ev => {
  const row = ev.target.closest('.track');
  if (!row || !isVideoTab() || state.job || ev.button !== 0 || ev.target.closest('button, input')) return;
  const list = $('tracks');
  const startY = ev.clientY;
  let dragging = false;
  let scrollTimer = null;
  let lastY = startY;

  const place = y => {
    const others = [...list.children].filter(r => r !== row);
    const before = others.find(r => {
      const b = r.getBoundingClientRect();
      return y < b.top + b.height / 2;
    });
    // FLIP: remember positions, move, animate from old position.
    const first = new Map(others.map(r => [r, r.getBoundingClientRect().top]));
    if (before) {
      if (row.nextElementSibling !== before) list.insertBefore(row, before);
    } else if (list.lastElementChild !== row) {
      list.append(row);
    }
    for (const [r, top] of first) {
      const dy = top - r.getBoundingClientRect().top;
      if (dy) {
        r.style.transition = 'none';
        r.style.transform = `translateY(${dy}px)`;
        requestAnimationFrame(() => { r.style.transition = ''; r.style.transform = ''; });
      }
    }
  };

  const autoscroll = () => {
    const b = list.getBoundingClientRect();
    const edge = 40;
    const d = lastY < b.top + edge ? -12 : lastY > b.bottom - edge ? 12 : 0;
    if (d) { list.scrollTop += d; place(lastY); }
  };

  const move = e => {
    lastY = e.clientY;
    if (!dragging) {
      if (Math.abs(e.clientY - startY) < 5) return;
      dragging = true;
      row.classList.add('dragging');
      list.classList.add('sorting');
      row.setPointerCapture(ev.pointerId);
      scrollTimer = setInterval(autoscroll, 30);
    }
    place(e.clientY);
  };
  const up = () => {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', up);
    window.removeEventListener('pointercancel', up);
    clearInterval(scrollTimer);
    if (!dragging) return;
    row.classList.remove('dragging');
    list.classList.remove('sorting');
    const order = [...list.children].map(r => r.dataset.path);
    cur().items.sort((a, b) => order.indexOf(a.path) - order.indexOf(b.path));
    touched();
    renderList();
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', up);
  window.addEventListener('pointercancel', up);
});

// ------------------------------------------------------------ add input

async function pickForTab() {
  if (state.job) return;
  try {
    if (isVideoTab()) await addVideos(await invoke('pick_videos'));
    else if (state.tab === 'data') addEntries(await invoke('pick_files', { folders: false, extensions: null }));
    else if (state.tab === 'iso') setIso(await invoke('pick_files', { folders: false, extensions: ['iso'] }));
  } catch (e) {
    console.error('pick', e);
  }
}
$('drop').addEventListener('click', pickForTab);
$('drop').addEventListener('keydown', ev => {
  if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); pickForTab(); }
});

function dropped(paths) {
  if (state.job) return;
  if (isVideoTab()) addVideos(paths);
  else if (state.tab === 'data') addEntries(paths);
  else if (state.tab === 'iso') setIso(paths);
}

const drop = $('drop');
if (IS_TAURI) {
  // Native file drop: the whole window accepts files, the drop zone glows.
  tauri.webview.getCurrentWebview().onDragDropEvent(e => {
    const p = e.payload;
    if (p.type === 'enter' || p.type === 'over') drop.classList.add('dragover');
    else drop.classList.remove('dragover');
    if (p.type === 'drop') dropped(p.paths);
  });
} else {
  // Browser preview: files have no real paths, use their names.
  ['dragenter', 'dragover'].forEach(n => window.addEventListener(n, ev => { ev.preventDefault(); drop.classList.add('dragover'); }));
  ['dragleave', 'drop'].forEach(n => window.addEventListener(n, ev => { ev.preventDefault(); drop.classList.remove('dragover'); }));
  window.addEventListener('drop', ev => dropped([...ev.dataTransfer.files].map(f => 'C:\\Videos\\' + f.name)));
}

// --------------------------------------------------------------- summary

let summarySeq = 0;
async function updateSummary() {
  if (state.tab === 'data') return updateDataSummary();
  if (state.tab === 'iso') return updateIsoSummary();
  const tab = state.tab;
  const bd = tab === 'bluray';
  const seq = ++summarySeq;
  const items = cur().items;
  const ok = items.filter(t => t.status === 'ok');
  const media = cur().media;
  let s;
  try {
    s = bd
      ? await invoke('bluray_summary', { paths: ok.map(t => t.path), media })
      : await invoke('dvd_summary', { paths: ok.map(t => t.path), media, aspect: $('aspect').value });
  } catch (e) {
    console.error('summary', e);
    return;
  }
  if (seq !== summarySeq || state.tab !== tab) return; // outdated
  state.summary = s;
  const pending = items.filter(t => t.status === 'pending').length;
  const errors = items.filter(t => t.status === 'error').length;

  $('total').textContent = hms(s.totalS);
  $('capmedia').textContent = '/ ' + MEDIA_NAMES[media];
  if (!bd) $('aspect').options[0].text = s.titles ? `Auto (${s.aspect})` : 'Auto';
  setMeter(s.usedFraction, s.fits);
  $('quality-wrap').hidden = false;

  const fit = $('fit');
  const q = $('quality');
  if (s.titles === 0) {
    setChip(fit, 'dim', pending ? 'analysiere …' : 'leer', pending > 0);
    $('kbps').textContent = '– kbit/s';
    q.textContent = '–';
    q.className = '';
  } else if (!s.fits) {
    setChip(fit, 'red', 'zu lang');
    $('kbps').textContent = media === 'dvd5' ? 'DVD-9 wählen oder kürzen'
      : media === 'bd25' ? 'BD-50 wählen oder kürzen' : 'Titel entfernen';
    q.textContent = 'passt nicht';
    q.className = 'quality-bad';
  } else {
    setChip(fit, pending ? 'dim' : 'green', pending ? `analysiere ${pending} …` : 'passt', pending > 0);
    $('kbps').textContent = `${s.videoKbps.toLocaleString('de-CH')} kbit/s`;
    q.textContent = s.quality.split(' – ')[0];
    q.title = s.quality;
    q.className = /^(sehr )?gut/.test(s.quality) ? 'quality-good' : /^mittel/.test(s.quality) ? 'quality-ok' : 'quality-bad';
  }

  const n = items.length;
  $('listinfo').textContent = n
    ? `${n} Titel${errors ? ` (${errors} fehlerhaft)` : ''} · ${playMode()}`
    : playMode();
  $('sort-name').disabled = $('sort-date').disabled = n < 2 || !!state.job;
  $('clear').disabled = n < 1 || !!state.job;

  const title = cur().title.trim() || (bd ? 'BLURAY' : 'DVD');
  state.plan = {
    ready: s.titles > 0 && s.fits && !pending && !errors,
    reason: s.titles === 0 ? (pending ? 'Videos werden analysiert …' : 'Videos hinzufügen, um zu beginnen')
      : pending ? `${pending} Video(s) in Analyse`
      : errors ? `${errors} Video(s) nicht lesbar – entfernen`
      : !s.fits ? 'Passt nicht auf die Disc' : '',
    headline: `${title} · ${s.titles} Titel · ${hms(s.totalS)} → ${MEDIA_NAMES[media]} ${s.aspect}`,
    neededBytes: s.usedFraction * s.capacityBytes,
    steps: !s.titles ? [] : bd ? [
      [`${s.titles} Titel → H.264 1920×1080`, s.videoKbps ? `${s.videoKbps} kbit/s` : ''],
      ['Blu-ray-Struktur + ISO (tsMuxeR, UDF 2.50)', $('chapters').value === '0' ? 'Kapitel je Titel' : `Kapitel ${$('chapters').value} min`],
      ['Brennen', ''],
    ] : [
      [`${s.titles} Titel → MPEG-2 PAL ${s.aspect}`, s.videoKbps ? `${s.videoKbps} kbit/s` : ''],
      ...(state.dvd.menu.on ? [[`Menü «${themeName(state.dvd.menu.theme)}»`, state.dvd.menu.bg ? 'eigenes Bild' : '']] : []),
      ['DVD-Struktur (dvdauthor)', $('chapters').value === '0' ? 'ohne Kapitel' : `Kapitel ${$('chapters').value} min`],
      ['Image (UDF 1.02) + Brennen', ''],
    ],
  };
  renderFooter();
  if (!bd) scheduleMenuPreview();
}

function setMeter(fraction, fits) {
  const pct = Math.round(fraction * 100);
  $('meterfill').style.width = Math.min(100, pct) + '%';
  $('meter').classList.toggle('over', !fits);
  $('meter').setAttribute('aria-valuenow', String(Math.min(100, pct)));
  $('meter').title = `${pct} % belegt`;
}

/** Data disc: plain byte count + ~3 % filesystem overhead. */
function updateDataSummary() {
  const items = state.data.items;
  const ok = items.filter(t => t.status === 'ok');
  const pending = items.filter(t => t.status === 'pending').length;
  const errors = items.filter(t => t.status === 'error').length;
  const dups = duplicateNames(items);
  const bytes = ok.reduce((s, t) => s + t.info.bytes, 0);
  const files = ok.reduce((s, t) => s + t.info.files, 0);
  const dirs = ok.reduce((s, t) => s + t.info.dirs, 0);
  const media = state.data.media;
  const cap = CAPACITY[media];
  const needed = bytes * 1.03 + 2e6 + files * 2048;
  const fits = needed <= cap;

  $('total').textContent = formatSize(bytes);
  $('capmedia').textContent = '/ ' + MEDIA_NAMES[media];
  setMeter(needed / cap, fits);
  $('kbps').textContent = `${files.toLocaleString('de-CH')} Dateien · ${dirs.toLocaleString('de-CH')} Ordner`;
  $('quality-wrap').hidden = true;
  if (!items.length) setChip($('fit'), 'dim', 'leer');
  else if (!fits) setChip($('fit'), 'red', 'zu gross');
  else if (pending) setChip($('fit'), 'dim', 'zähle …', true);
  else setChip($('fit'), 'green', `passt · ${formatSize(Math.max(0, cap - needed))} frei`);

  const n = items.length;
  $('listinfo').textContent = n ? `${n} Einträge` : 'ISO 9660 + Joliet + UDF';
  $('clear').disabled = n < 1 || !!state.job;

  const label = state.data.title.trim() || 'DATEN';
  state.plan = {
    ready: n > 0 && fits && !pending && !errors && !dups.length,
    reason: !n ? 'Dateien oder Ordner hinzufügen'
      : pending ? 'Grösse wird ermittelt …'
      : errors ? `${errors} Eintrag/Einträge nicht lesbar – entfernen`
      : dups.length ? `Name doppelt: ${dups[0]} – einen davon entfernen`
      : !fits ? `Zu gross für ${MEDIA_NAMES[media]}` : '',
    headline: `${label} · ${formatSize(bytes)} → ${MEDIA_NAMES[media]}`,
    neededBytes: needed,
    steps: n ? [['Image erstellen (ISO 9660 + Joliet + UDF)', formatSize(bytes)], ['Brennen', '']] : [],
  };
  renderFooter();
}

/** ISO tab: one existing image, burn only. */
function updateIsoSummary() {
  const t = state.iso.items[0];
  const media = state.iso.media;
  const cap = CAPACITY[media];
  const bytes = t && t.info ? t.info.bytes : 0;
  const fits = bytes <= cap;
  $('total').textContent = formatSize(bytes);
  $('capmedia').textContent = '/ ' + MEDIA_NAMES[media];
  setMeter(bytes / cap, fits);
  $('kbps').textContent = t ? t.name : 'keine Datei';
  $('quality-wrap').hidden = true;
  if (!t) setChip($('fit'), 'dim', 'leer');
  else if (t.status === 'pending') setChip($('fit'), 'dim', 'prüfe …', true);
  else if (!fits) setChip($('fit'), 'red', 'zu gross');
  else setChip($('fit'), 'green', 'passt');
  $('listinfo').textContent = t ? '1 Image' : 'Fertige .iso-Datei brennen';
  $('clear').disabled = !t || !!state.job;
  state.plan = {
    ready: !!t && t.status === 'ok' && fits,
    reason: !t ? 'ISO-Datei hinzufügen' : t.status === 'error' ? t.error : !fits ? `Zu gross für ${MEDIA_NAMES[media]}` : 'Wird geprüft …',
    headline: t ? `${t.name} · ${formatSize(bytes)}` : '',
    neededBytes: bytes,
    steps: t ? [['Brennen', formatSize(bytes)]] : [],
  };
  renderFooter();
}

function renderIdle() {
  state.plan = { ready: false, reason: 'Noch nicht verfügbar', headline: '', steps: [] };
  $('listinfo').textContent = '';
  renderFooter();
}

// ---------------------------------------------------------------- footer

function renderFooter() {
  const footer = $('footer');
  footer.classList.toggle('done', !!(state.result && state.result.ok));
  footer.classList.toggle('failed', !!(state.result && !state.result.ok));
  if (state.job) return renderJob();
  if (state.result) return renderResult();
  const p = state.plan || { steps: [] };
  $('runlabel').textContent = p.ready ? 'Bereit' : 'Noch nicht bereit';
  $('runtitle').textContent = p.headline || p.reason || '';
  $('runtitle').title = '';
  $('fill').style.width = '0%';
  $('pct').textContent = p.ready ? 'Nur ISO speichern oder direkt brennen' : (p.headline ? p.reason : '–');
  const steps = $('steps');
  steps.replaceChildren(...p.steps.map(([text, extra], i) => {
    const li = el('li', 'step');
    li.append(el('span', 'icon', String(i + 1)), el('span', 'text', text), el('span', 'mono', extra));
    return li;
  }));
  renderActions();
}

/** Why burning is not possible right now (or '' if it is). */
function burnBlocker() {
  const d = currentDrive();
  const m = d && d.media;
  if (!d) return 'Kein Brenner gefunden';
  if (!m) return 'Kein Medium im Laufwerk';
  if (!m.writable) return `${m.kind}: ${m.status}`;
  if (!m.blank && !m.overwritable) {
    return m.rewritable ? `${m.kind} ist beschrieben – zuerst löschen (start.bat erase)` : `${m.kind} ist bereits beschrieben`;
  }
  const need = state.plan && state.plan.neededBytes;
  if (need && m.totalBytes && need > m.totalBytes) return `Inhalt passt nicht auf die eingelegte ${m.kind}`;
  return '';
}

function renderActions() {
  const iso = $('btn-iso');
  const burn = $('btn-burn');
  iso.classList.toggle('cancel', !!state.job);
  if (state.job) {
    const step = state.job.steps[state.job.index];
    const locked = uncancellable(step);
    iso.textContent = state.job.cancelling ? 'Breche ab …' : 'Abbrechen';
    iso.disabled = locked || state.job.cancelling;
    iso.title = locked ? 'Dieser Schritt kann nicht sicher abgebrochen werden' : 'Auftrag abbrechen';
    burn.textContent = step === 'Brennen' ? 'Brennt …' : /löschen/i.test(step || '') ? 'Löscht …' : 'Läuft …';
    burn.disabled = true;
    return;
  }
  iso.textContent = 'Nur ISO';
  burn.textContent = 'Brennen';
  const p = state.plan || {};
  const missing = tabTools().filter(toolMissing);
  const base = missing.length ? `${missing.join(', ')} fehlt – siehe Tool-Status oben rechts`
    : !p.ready ? p.reason : '';
  iso.disabled = !!base;
  iso.title = base || 'Image erstellen und als .iso speichern';
  const blocker = base || burnBlocker();
  burn.disabled = !!blocker;
  burn.title = blocker || (state.tab === 'iso'
    ? 'Image auf die eingelegte Disc brennen'
    : 'Image erstellen und auf die eingelegte Disc brennen');
}

function renderJob() {
  const j = state.job;
  const n = j.steps.length;
  const i = Math.min(j.index, n - 1);
  $('runlabel').textContent = j.cancelling ? 'Breche ab …' : `Läuft · Schritt ${i + 1} von ${n}`;
  $('runtitle').textContent = j.steps[i] || 'Vorbereiten …';
  $('runtitle').title = $('runtitle').textContent;
  const pct = Math.round((j.fraction || 0) * 100);
  const erasing = /löschen/i.test(j.steps[i] || '');
  $('fill').classList.toggle('indeterminate', erasing);
  $('fill').style.width = pct + '%';
  let eta = '';
  const elapsed = (Date.now() - (j.stepStart[i] || Date.now())) / 1000;
  if (j.remainingS != null) eta = ` · noch ${mmss(j.remainingS)}`;
  else if (j.fraction > 0.03 && j.fraction < 1) eta = ` · noch ${mmss(elapsed / j.fraction - elapsed)}`;
  $('pct').textContent = erasing
    ? `läuft seit ${mmss(elapsed)} · schnell ≈ 1–2 min, vollständig bis 1 h`
    : `${pct} %${eta}${j.detail ? ' · ' + j.detail : ''}`;

  // Window of three steps around the current one.
  const from = Math.max(0, Math.min(i - 1, n - 3));
  const steps = $('steps');
  steps.replaceChildren();
  for (let k = from; k < Math.min(n, from + 3); k++) {
    const cls = k < i ? 'done' : k === i ? 'active' : '';
    const li = el('li', 'step ' + cls);
    const icon = el('span', 'icon', k < i ? '✓' : k === i ? '' : String(k + 1));
    if (k === i) icon.append(el('span', 'dot pulse'));
    const extra = k < i && j.stepStart[k + 1] ? mmss((j.stepStart[k + 1] - j.stepStart[k]) / 1000)
      : k === i ? `${pct} %` : '';
    li.append(icon, el('span', 'text', j.steps[k]), el('span', 'mono', extra));
    steps.append(li);
  }
  renderActions();
}

function renderResult() {
  const r = state.result;
  $('fill').classList.remove('indeterminate');
  $('fill').style.width = r.ok ? '100%' : $('fill').style.width;
  $('runlabel').textContent = r.label;
  $('runtitle').textContent = r.text;
  $('runtitle').title = r.text;
  const pct = $('pct');
  pct.replaceChildren(document.createTextNode(r.detail || ''));
  if (r.iso) {
    const a = el('button', 'linkbtn', 'Im Explorer zeigen');
    a.type = 'button';
    a.addEventListener('click', () => invoke('reveal', { path: r.iso }));
    pct.append(document.createTextNode(r.detail ? ' · ' : ''), a);
  }
  $('steps').replaceChildren();
  renderActions();
}

// ------------------------------------------------------------------- jobs

listen('job-event', ev => {
  const j = state.job;
  if (!j) return;
  if (ev.type === 'plan') {
    j.steps = ev.steps;
  } else if (ev.type === 'step') {
    j.index = ev.index;
    j.stepStart[ev.index] = Date.now();
    j.fraction = 0;
    j.detail = null;
    j.remainingS = null;
  } else if (ev.type === 'progress') {
    j.fraction = ev.fraction;
    j.detail = ev.detail;
    j.remainingS = ev.remainingS;
  }
  renderJob();
});

function setBusy(busy) {
  document.querySelector('.app').classList.toggle('busy', busy);
  if (busy) $('erase').hidden = true;
  for (const id of ['title', 'mediasize', 'aspect', 'chapters', 'menu-mode', 'drive', 'menu-edit']) $(id).disabled = busy;
  document.querySelectorAll('.tab, .sortbar .btn').forEach(b => { b.disabled = busy; });
}

function jobRequest(extra) {
  const tab = state.tab;
  const t = cur();
  return {
    kind: tab,
    paths: t.items.map(x => x.path),
    title: t.title.trim() || ({ dvd: 'DVD', bluray: 'BLURAY' }[tab] || 'DATEN'),
    media: t.media,
    aspect: $('aspect').value,
    chapters: Number($('chapters').value),
    menu: tab === 'dvd' && state.dvd.menu.on,
    menuTheme: state.dvd.menu.theme,
    menuBg: state.dvd.menu.bg,
    names: tab === 'dvd' ? t.items.map(x => x.label || '') : [],
    isoPath: null,
    burn: null,
    ...extra,
  };
}

async function runJob(req) {
  const started = Date.now();
  const burning = !!req.burn && req.kind !== 'erase';
  if (burning) music.play(true);
  state.result = null;
  state.job = { steps: ['Vorbereiten …'], index: 0, stepStart: [Date.now()], fraction: 0, detail: null, remainingS: null, cancelling: false };
  setBusy(true);
  renderFooter();
  try {
    const done = await invoke('start_job', { req });
    const took = mmss(done.seconds || (Date.now() - started) / 1000);
    state.result = req.kind === 'erase'
      ? { ok: true, label: `Fertig ✓ · ${took}`, text: 'Disc gelöscht – bereit zum Brennen', detail: '' }
      : done.burned
      ? { ok: true, label: `Fertig ✓ · ${took}`, text: 'Disc gebrannt – kann entnommen werden', detail: req.burn.verify ? 'geprüft' : '' }
      : { ok: true, label: `Fertig ✓ · ${took}`, text: `ISO gespeichert · ${formatSize(done.isoBytes)}`, detail: done.iso, iso: done.iso };
  } catch (e) {
    const msg = String(e);
    const cancelled = /^Abgebrochen/.test(msg);
    state.result = { ok: false, label: cancelled ? 'Abgebrochen' : 'Fehlgeschlagen', text: cancelled ? 'Der Auftrag wurde abgebrochen.' : msg.split('\n')[0], detail: cancelled ? 'Zwischendateien wurden entfernt' : msg.split('\n').slice(1).join(' ') };
  } finally {
    state.job = null;
    setBusy(false);
    renderFooter();
    refreshDrives();
    if (burning) music.stop(true);
  }
}

$('btn-iso').addEventListener('click', async () => {
  if (state.job) {
    state.job.cancelling = true;
    renderJob();
    invoke('cancel_job');
    return;
  }
  const name = (cur().title.trim() || ({ dvd: 'DVD', bluray: 'Blu-ray' }[state.tab] || 'Daten')).replace(/[\\/:*?"<>|]/g, '_');
  const path = await invoke('pick_iso_path', { name });
  if (path) runJob(jobRequest({ isoPath: path }));
});

$('btn-burn').addEventListener('click', async () => {
  const d = currentDrive();
  const m = d && d.media;
  if (!m || state.job) return;
  const p = state.plan;
  const body = $('confirm-body');
  const dl = el('dl');
  const row = (k, v) => dl.append(el('dt', null, k), el('dd', null, v));
  row('Laufwerk', driveLabel(d));
  row('Medium', `${m.kind} · ${m.status}`);
  row('Inhalt', p.headline);
  const check = el('label', 'check');
  const box = el('input');
  box.type = 'checkbox';
  box.checked = !!state.verify;
  check.append(box, el('span', null, 'Nach dem Brennen prüfen '), el('span', 'label', '(dauert etwa doppelt so lange)'));
  body.replaceChildren(dl, check);
  if (!m.blank) body.append(el('p', 'warn', `⚠ Der bisherige Inhalt der ${m.kind} wird überschrieben.`));
  body.append(el('p', 'label', 'Während des Brennens das Laufwerk nicht öffnen. Brennen lässt sich nicht abbrechen.'));
  if (await confirmDialog()) {
    state.verify = box.checked;
    runJob(jobRequest({ burn: { driveId: d.id, verify: box.checked } }));
  }
});

$('erase').addEventListener('click', async () => {
  const d = currentDrive();
  const m = d && d.media;
  if (!m || state.job) return;
  const body = $('confirm-body');
  const dl = el('dl');
  dl.append(el('dt', null, 'Laufwerk'), el('dd', null, driveLabel(d)),
    el('dt', null, 'Medium'), el('dd', null, `${m.kind} · ${m.status}`));
  const choice = el('div', 'choice');
  choice.innerHTML = `
    <label><input type="radio" name="erase-mode" value="quick" checked>
      <span>Schnell <span class="label">– reicht fast immer, ca. 1–2 Minuten</span></span></label>
    <label><input type="radio" name="erase-mode" value="full">
      <span>Vollständig <span class="label">– überschreibt alles, bis zu 1 Stunde</span></span></label>`;
  body.replaceChildren(dl, choice, el('p', 'warn', `⚠ Alle Daten auf der ${m.kind} gehen verloren.`));
  if (!(await confirmDialog('Disc löschen?', 'Löschen'))) return;
  const full = body.querySelector('input[value="full"]').checked;
  runJob({ kind: 'erase', paths: [], title: '', media: 'dvd5', aspect: '', chapters: 0, isoPath: null,
           burn: { driveId: d.id, verify: false }, fullErase: full });
});

function confirmDialog(title = 'Jetzt brennen?', yes = 'Brennen') {
  const dlg = $('confirm');
  $('confirm-title').textContent = title;
  $('confirm-yes').textContent = yes;
  return new Promise(resolve => {
    const done = ok => {
      $('confirm-yes').onclick = $('confirm-no').onclick = dlg.oncancel = null;
      dlg.close();
      resolve(ok);
    };
    $('confirm-yes').onclick = () => done(true);
    $('confirm-no').onclick = () => done(false);
    dlg.oncancel = ev => { ev.preventDefault(); done(false); };
    dlg.showModal();
    $('confirm-no').focus();
  });
}

// ------------------------------------------------------------ burn music
// Endless random playlist while burning, with a small Winamp-style player.

const music = (() => {
  const SONGS = ['Burn It To A DVD.mp3', 'from memories to dvd.mp3', 'laser beam.mp3'];
  const BARS = 12;
  const audio = new Audio();
  audio.preload = 'none';
  const canvas = $('mp-eq');
  const g = canvas.getContext('2d');
  let index = -1;
  let graph = null; // { analyser, data } – created on first play (needs a user gesture)
  let fadeTimer = null;
  let raf = 0;
  const levels = new Array(BARS).fill(0);
  const peaks = new Array(BARS).fill(0);

  const title = name => name.replace(/\.mp3$/i, '');

  function connect() {
    if (graph) return;
    try {
      const ctx = new (window.AudioContext || window.webkitAudioContext)();
      const analyser = ctx.createAnalyser();
      analyser.fftSize = 64;
      analyser.smoothingTimeConstant = 0.6;
      ctx.createMediaElementSource(audio).connect(analyser);
      analyser.connect(ctx.destination);
      graph = { ctx, analyser, data: new Uint8Array(analyser.frequencyBinCount) };
    } catch (e) {
      console.warn('equalizer', e);
      graph = { ctx: null, analyser: null, data: null };
    }
  }

  function showSong() {
    const box = $('mp-song');
    const text = el('span', null, index < 0 ? 'Brenn-Musik' : title(SONGS[index]));
    box.replaceChildren(text);
    box.title = text.textContent;
    const playing = !audio.paused;
    $('player').classList.toggle('playing', playing);
    $('mp-play').title = playing ? 'Läuft' : 'Musik abspielen';
    // Scroll only titles that do not fit.
    if (playing && text.scrollWidth > box.clientWidth) {
      text.classList.add('scroll');
      text.style.setProperty('--marquee', `${Math.max(6, text.textContent.length * 0.35)}s`);
    }
  }

  function pick() {
    if (SONGS.length < 2) return 0;
    let i;
    do i = Math.floor(Math.random() * SONGS.length); while (i === index);
    return i;
  }

  function load(i) {
    index = i;
    audio.src = 'mp3/' + encodeURIComponent(SONGS[i]);
  }

  async function start() {
    clearInterval(fadeTimer);
    audio.volume = 1;
    connect();
    if (graph.ctx && graph.ctx.state === 'suspended') graph.ctx.resume();
    try {
      await audio.play();
    } catch (e) {
      console.warn('music', e);
    }
    showSong();
    draw();
  }

  /** Start playing (no-op while playing). `fresh` (burn start) picks a new random song. */
  function play(fresh = false) {
    if (!audio.paused && !audio.ended) return;
    if (fresh || index < 0) load(pick());
    start();
  }

  function next() {
    load(pick());
    start();
  }

  /** Stop; `fade` lowers the volume over ~1.5 s first. */
  function stop(fade = false) {
    clearInterval(fadeTimer);
    if (audio.paused) return;
    if (!fade) {
      audio.pause();
      showSong();
      return;
    }
    fadeTimer = setInterval(() => {
      audio.volume = Math.max(0, audio.volume - 0.07);
      if (audio.volume === 0) {
        clearInterval(fadeTimer);
        audio.pause();
        audio.volume = 1;
        showSong();
      }
    }, 100);
  }

  function draw() {
    cancelAnimationFrame(raf);
    const W = canvas.width;
    const H = canvas.height;
    const bw = W / BARS;
    const grad = g.createLinearGradient(0, H, 0, 0);
    grad.addColorStop(0, '#00e5ff');
    grad.addColorStop(0.6, '#e93cff');
    grad.addColorStop(1, '#ff2e97');
    const frame = () => {
      const live = !audio.paused && graph && graph.analyser;
      if (live) graph.analyser.getByteFrequencyData(graph.data);
      let any = false;
      for (let b = 0; b < BARS; b++) {
        // Spread bars over the lower ~3/4 of the spectrum (where music has energy).
        const v = live ? graph.data[Math.floor((b * graph.data.length * 0.75) / BARS)] / 255 : 0;
        levels[b] = Math.max(v, levels[b] - 0.06);
        peaks[b] = Math.max(levels[b], peaks[b] - 0.015);
        if (levels[b] > 0 || peaks[b] > 0) any = true;
      }
      g.clearRect(0, 0, W, H);
      for (let b = 0; b < BARS; b++) {
        const x = b * bw + 1;
        const h = Math.round(levels[b] * (H - 4));
        g.fillStyle = grad;
        g.fillRect(x, H - h, bw - 3, h);
        g.fillStyle = 'rgba(255,255,255,0.85)';
        g.fillRect(x, H - Math.round(peaks[b] * (H - 4)) - 2, bw - 3, 2);
      }
      // Keep animating while music plays or bars are still falling.
      if (live || any) raf = requestAnimationFrame(frame);
    };
    frame();
  }

  audio.addEventListener('ended', next);
  audio.addEventListener('error', () => {
    console.warn('music: cannot load', audio.src);
    showSong();
  });
  $('mp-play').addEventListener('click', () => play());
  $('mp-stop').addEventListener('click', () => stop());
  $('mp-next').addEventListener('click', next);
  showSong();
  draw();
  return { play, stop, next, audio };
})();

// ------------------------------------------------------------- DVD menu

state.menuThemes = [];
const menuCache = new Map();
let menuTimer = null;

/** List header hint: how the disc starts. */
const playMode = () => (state.tab === 'dvd' && state.dvd.menu.on ? 'mit Menü' : 'Autoplay · ohne Menü');
const themeName = id => (state.menuThemes.find(t => t.id === id) || { name: id }).name;

/** Preview arguments: current titles, or sample names while the list is empty. */
function menuArgs(theme, page = 0) {
  const ok = state.dvd.items.filter(t => t.status === 'ok');
  return {
    theme,
    title: state.dvd.title.trim() || 'DVD',
    paths: ok.length ? ok.map(t => t.path) : ['Titel 1.mp4', 'Titel 2.mp4', 'Titel 3.mp4'],
    names: ok.map(t => t.label || ''),
    background: state.dvd.menu.bg,
    page,
  };
}

/** Rendered preview (data URL), cached per design + content + page. */
function menuPreview(theme, page = 0) {
  const args = menuArgs(theme, page);
  const key = JSON.stringify(args);
  if (!menuCache.has(key)) {
    if (menuCache.size > 80) menuCache.clear();
    const p = invoke('menu_preview', args);
    p.catch(() => menuCache.delete(key));
    menuCache.set(key, p);
  }
  return { key, promise: menuCache.get(key) };
}

function renderMenu() {
  const m = state.dvd.menu;
  $('menu-mode').value = m.on ? 'on' : 'off';
  $('menu-body').hidden = !m.on;
  const t = state.menuThemes.find(x => x.id === m.theme);
  $('menu-name').textContent = t ? t.name : m.theme;
  $('menu-thumb').title = t ? `${t.name} – ${t.description}. Klicken zum Bearbeiten.` : 'Menü bearbeiten';
  $('menu-edit').classList.toggle('on', m.on);
  $('menu-edit').textContent = m.on ? 'Menü ✓' : 'Menü …';
}

function scheduleMenuPreview() {
  if (!state.dvd.menu.on) return;
  clearTimeout(menuTimer);
  menuTimer = setTimeout(async () => {
    const { key, promise } = menuPreview(state.dvd.menu.theme);
    const thumb = $('menu-thumb');
    thumb.classList.add('loading');
    try {
      const url = await promise;
      if (key === JSON.stringify(menuArgs(state.dvd.menu.theme))) $('menu-img').src = url;
    } catch (e) {
      console.error('menu_preview', e);
      $('menu-thumb').title = 'Vorschau nicht möglich: ' + e;
    } finally {
      thumb.classList.remove('loading');
    }
  }, 350);
}

function setMenu(changes) {
  Object.assign(state.dvd.menu, changes);
  touched();
  renderMenu();
  updateSummary();
  if ($('editor').open) renderEditor();
}

async function openGallery() {
  const grid = $('gallery-grid');
  const cards = state.menuThemes.map(t => {
    const card = el('button', 'gallery-card loading');
    card.type = 'button';
    card.classList.toggle('selected', t.id === state.dvd.menu.theme);
    const shot = el('div', 'shot');
    const img = el('img');
    img.alt = t.name;
    shot.append(img);
    card.append(shot, el('strong', null, t.name), el('span', 'label', t.description));
    card.addEventListener('click', () => {
      $('gallery').close();
      setMenu({ theme: t.id });
    });
    return { t, card, img };
  });
  grid.replaceChildren(...cards.map(c => c.card));
  $('gallery').showModal();
  (cards.find(c => c.t.id === state.dvd.menu.theme) || cards[0])?.card.focus();
  // Render a few at a time – each preview is an ffmpeg run.
  const queue = [...cards];
  const worker = async () => {
    for (let c = queue.shift(); c; c = queue.shift()) {
      try {
        c.img.src = await menuPreview(c.t.id).promise;
      } catch (e) {
        c.card.title = 'Vorschau nicht möglich: ' + e;
      }
      c.card.classList.remove('loading');
    }
  };
  await Promise.all([worker(), worker(), worker()]);
}

// ----------------------------------------------------------- menu editor

const editor = { page: 0, timer: null };

const menuTitles = () => state.dvd.items.filter(t => t.status === 'ok');
const menuPages = () => Math.max(1, Math.ceil(menuTitles().length / 8));

function openEditor() {
  if (state.job) return;
  if (!state.dvd.menu.on) setMenu({ on: true });
  editor.page = 0;
  const sel = $('ed-theme');
  sel.replaceChildren(...state.menuThemes.map(t => {
    const o = el('option', null, t.name);
    o.value = t.id;
    return o;
  }));
  $('ed-title').value = state.dvd.title;
  renderEditorNames();
  renderEditor();
  $('editor').showModal();
  $('ed-theme').focus();
}

function renderEditorNames() {
  const titles = menuTitles();
  const list = $('ed-names');
  if (!titles.length) {
    list.replaceChildren(el('li', 'label hint', 'Noch keine Videos in der Liste.'));
    return;
  }
  list.replaceChildren(...titles.map((t, i) => {
    const li = el('li');
    const input = el('input', 'input');
    input.value = t.label || '';
    input.placeholder = defaultMenuName(t);
    input.maxLength = 60;
    input.setAttribute('aria-label', `Name von Titel ${i + 1}`);
    input.addEventListener('input', () => {
      setLabel(t, input.value);
      editor.page = Math.floor(i / 8);
      scheduleEditorPreview();
    });
    li.append(el('span', 'no', String(i + 1).padStart(2, '0')), input);
    return li;
  }));
}

function renderEditor() {
  const m = state.dvd.menu;
  const t = state.menuThemes.find(x => x.id === m.theme);
  $('ed-theme').value = m.theme;
  $('ed-theme-desc').textContent = t ? t.description : '';
  $('ed-bg-name').textContent = m.bg ? m.bg.split(/[\\/]/).pop() : 'vom Design';
  $('ed-bg-name').title = m.bg || '';
  $('ed-bg').textContent = m.bg ? 'Entfernen' : 'Foto …';
  const pages = menuPages();
  editor.page = Math.min(editor.page, pages - 1);
  $('ed-pager').hidden = pages < 2;
  $('ed-page').textContent = `Seite ${editor.page + 1} / ${pages}`;
  $('ed-prev').disabled = editor.page === 0;
  $('ed-next').disabled = editor.page >= pages - 1;
  scheduleEditorPreview(0);
}

function scheduleEditorPreview(delay = 300) {
  clearTimeout(editor.timer);
  $('ed-page').textContent = `Seite ${editor.page + 1} / ${menuPages()}`;
  editor.timer = setTimeout(async () => {
    const page = editor.page;
    const { key, promise } = menuPreview(state.dvd.menu.theme, page);
    $('ed-shot').classList.add('loading');
    try {
      const url = await promise;
      if (key === JSON.stringify(menuArgs(state.dvd.menu.theme, editor.page))) $('ed-img').src = url;
    } catch (e) {
      console.error('menu_preview', e);
      $('ed-shot').title = 'Vorschau nicht möglich: ' + e;
    } finally {
      $('ed-shot').classList.remove('loading');
    }
  }, delay);
}

function closeEditor() {
  $('editor').close();
  renderList();
}

$('menu-mode').addEventListener('change', () => setMenu({ on: $('menu-mode').value === 'on' }));
$('menu-pick').addEventListener('click', openEditor);
$('menu-thumb').addEventListener('click', openEditor);
$('menu-edit').addEventListener('click', openEditor);
$('gallery-close').addEventListener('click', () => $('gallery').close());
$('ed-gallery').addEventListener('click', openGallery);
$('ed-theme').addEventListener('change', () => setMenu({ theme: $('ed-theme').value }));
$('ed-title').addEventListener('input', () => {
  state.dvd.title = $('ed-title').value;
  if (state.tab === 'dvd') $('title').value = state.dvd.title;
  touched();
  updateSummary();
  scheduleEditorPreview();
});
$('ed-bg').addEventListener('click', async () => {
  if (state.dvd.menu.bg) return setMenu({ bg: null });
  const picked = await invoke('pick_files', { folders: false, extensions: ['jpg', 'jpeg', 'png', 'bmp', 'webp'] });
  if (picked && picked.length) setMenu({ bg: picked[0] });
});
$('ed-prev').addEventListener('click', () => { editor.page = Math.max(0, editor.page - 1); renderEditor(); });
$('ed-next').addEventListener('click', () => { editor.page += 1; renderEditor(); });
$('ed-close').addEventListener('click', closeEditor);
$('editor').addEventListener('close', () => { renderList(); });
$('ed-off').addEventListener('click', () => { setMenu({ on: false }); closeEditor(); });
invoke('menu_themes')
  .then(list => { state.menuThemes = list; renderMenu(); updateSummary(); })
  .catch(e => console.error('menu_themes', e));

// --------------------------------------------------------------- settings

$('title').addEventListener('input', () => { cur().title = $('title').value; touched(); updateSummary(); });
$('mediasize').addEventListener('change', () => {
  cur().media = $('mediasize').value;
  cur().mediaTouched = true;
  touched();
  updateSummary();
});
for (const id of ['aspect', 'chapters']) $(id).addEventListener('change', () => { touched(); updateSummary(); });

// ------------------------------------------------------------------ init

renderSettings();
refreshDrives();
refreshTools();
renderList();
invoke('initial_inputs').then(addVideos).catch(e => console.error('initial_inputs', e));
// Media changes (disc inserted/ejected) are picked up by polling.
setInterval(() => { if (!document.hidden) refreshDrives(); }, 4000);
