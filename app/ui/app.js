// DVDBurner frontend glue.
//
// Inside Tauri, `window.__TAURI__` is available (withGlobalTauri) and calls go
// to the Rust commands in app/src-tauri. In a plain browser (launch.json
// "ui-mockup" preview) we fall back to mock data so the UI stays testable.
'use strict';

const tauri = window.__TAURI__;
const IS_TAURI = !!(tauri && tauri.core);

const $ = id => document.getElementById(id);

// ------------------------------------------------------------------ mock

const MOCK_VIDEOS = {
  'Ferien Tessin – Tag 1.mp4': { w: 1920, h: 1080, fps: 29.97, codec: 'h264', audio: true, shape: 'wide', dur: 2533, date: '2025-07-14T10:22' },
  'Lido Locarno (Handy).mov': { w: 1080, h: 1920, fps: 30, codec: 'hevc', audio: false, shape: 'portrait', dur: 227, date: '2025-07-15T15:03' },
  'Hochzeit 1998 (digitalisiert).avi': { w: 720, h: 576, fps: 25, codec: 'dvvideo', audio: true, shape: 'standard', dur: 4325, date: null },
  'Ferien Tessin – Tag 2.mp4': { w: 1920, h: 1080, fps: 25, codec: 'h264', audio: true, shape: 'wide', dur: 1810, date: '2025-07-13T09:10' },
};

const MOCK = {
  list_drives: () => [
    {
      id: 'mock-1', name: 'ThinkPad Ultraslim DVD', letter: 'D:',
      media: { kind: 'DVD-R', status: 'leer', blank: true, writable: true, rewritable: false,
               totalBytes: 4_700_372_992, freeBytes: 4_700_372_992 },
    },
    { id: 'mock-2', name: 'ASUS BW-16D1HT', letter: 'E:', media: null },
  ],
  doctor: () => [
    { name: 'ffmpeg', required: true, path: 'C:\\ffmpeg\\bin\\ffmpeg.exe' },
    { name: 'ffprobe', required: true, path: 'C:\\ffmpeg\\bin\\ffprobe.exe' },
    { name: 'dvdauthor', required: true, path: 'tools\\dvdstyler\\dvdauthor.exe' },
    { name: 'tsMuxeR', required: true, path: null },
    { name: 'xorriso', required: false, path: null },
  ],
  initial_inputs: () => [],
  pick_videos: () => Object.keys(MOCK_VIDEOS).map(n => 'C:\\Videos\\' + n),
  expand_inputs: ({ paths }) => paths,
  analyze_video: ({ path }) => {
    const name = path.split(/[\\/]/).pop();
    const v = MOCK_VIDEOS[name];
    if (!v) throw `${path}: keine Videospur gefunden`;
    return {
      path, name, durationS: v.dur, width: v.w, height: v.h, fps: v.fps, codec: v.codec,
      hasAudio: v.audio, shape: v.shape,
      dateMs: v.date ? Date.parse(v.date) : Date.parse('2024-01-01'), dateFromFile: !v.date,
    };
  },
  thumbnail: () => { throw 'kein Vorschaubild im Browser'; },
  dvd_summary: ({ paths, media, aspect }) => {
    const infos = paths.map(p => state.tracks.find(t => t.path === p)).filter(t => t && t.info).map(t => t.info);
    const total = infos.reduce((s, i) => s + i.durationS, 0);
    const cap = media === 'dvd9' ? 8_540_000_000 : 4_700_000_000;
    const kb = cap * 0.96 * 8 / Math.max(total, 1) / 1000 - 192;
    const kbps = total === 0 ? 8000 : kb < 2000 ? null : Math.min(8000, Math.floor(kb));
    const wide = infos.filter(i => i.shape === 'wide').reduce((s, i) => s + i.durationS, 0);
    const used = kbps ? total * (kbps + 192) * 125 / 0.96 / cap : total * 2192 * 125 / 0.96 / cap;
    const q = !kbps ? 'passt nicht' : kbps >= 6000 ? 'sehr gut' : kbps >= 4500 ? 'gut'
      : kbps >= 3000 ? 'mittel – bei viel Bewegung Artefakte möglich' : 'mässig – DVD-9 oder zwei Discs empfohlen';
    return {
      titles: infos.length, totalS: total, aspect: aspect !== 'auto' ? aspect : wide * 2 >= total ? '16:9' : '4:3',
      videoKbps: kbps, fits: !!kbps, usedFraction: used, quality: q, capacityBytes: cap,
    };
  },
};

function invoke(cmd, args = {}) {
  if (IS_TAURI) return tauri.core.invoke(cmd, args);
  return new Promise((res, rej) => setTimeout(() => {
    try { res(MOCK[cmd](args)); } catch (e) { rej(e); }
  }, cmd === 'analyze_video' ? 300 + Math.random() * 500 : 120));
}

// --------------------------------------------------------------- helpers

function formatGB(bytes) {
  return (bytes / 1e9).toLocaleString('de-CH', { maximumFractionDigits: 1 }) + ' GB';
}

function hms(sec) {
  sec = Math.round(sec);
  const h = Math.floor(sec / 3600), m = Math.floor(sec / 60) % 60, s = sec % 60;
  return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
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
  tab: 'dvd',
  /** @type {{path:string, name:string, status:'pending'|'ok'|'error', info?:object, thumb?:string, error?:string}[]} */
  tracks: [],
  summary: null,
};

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
  sel.disabled = false;
  for (const d of state.drives) sel.append(new Option(driveLabel(d), d.id));
  if (!state.drives.some(d => d.id === state.selectedDrive)) state.selectedDrive = state.drives[0].id;
  sel.value = state.selectedDrive;
  renderMedia();
}

function currentMedia() {
  const d = state.drives.find(x => x.id === state.selectedDrive);
  return d && d.media;
}

function renderMedia() {
  const chip = $('media');
  const m = currentMedia();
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
  if (loadingDrives) return;
  loadingDrives = true;
  try {
    const drives = await invoke('list_drives');
    const changed = JSON.stringify(drives) !== JSON.stringify(state.drives);
    state.drives = drives;
    if (changed) renderDrives();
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
});

// ----------------------------------------------------------------- tools

async function refreshTools() {
  const btn = $('tools');
  try {
    const tools = await invoke('doctor');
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
}

$('tools').addEventListener('click', refreshTools);

// ------------------------------------------------------------------ tabs

const SOON = {
  data: 'Daten-Discs kommen in Stufe 3 – bis dahin: start.bat data …',
  bluray: 'Blu-ray folgt nach der Video-DVD (Roadmap Schritt 5).',
};

document.querySelectorAll('.tab').forEach(t => t.addEventListener('click', () => {
  state.tab = t.dataset.tab;
  document.querySelectorAll('.tab').forEach(o => o.setAttribute('aria-selected', o === t));
  const dvd = state.tab === 'dvd';
  for (const id of ['drop', 'tracks']) $(id).hidden = !dvd;
  document.querySelector('.sortbar').hidden = !dvd;
  $('soon').hidden = dvd;
  $('soon').textContent = SOON[state.tab] || '';
}));

// ---------------------------------------------------------------- tracks

function trackMeta(t) {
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

function renderTrack(t, index) {
  const li = el('li', 'track ' + t.status);
  li.tabIndex = 0;
  li.dataset.path = t.path;
  li.append(el('span', 'no', String(index + 1).padStart(2, '0')));

  const thumb = el('span', 'thumb');
  if (t.thumb) {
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
  const name = el('div', 'name', t.name);
  name.title = t.path;
  const meta = el('div', 'meta', trackMeta(t));
  meta.title = meta.textContent;
  text.append(name, meta);
  li.append(text);

  if (t.status === 'ok') {
    const [color, label] = SHAPES[t.info.shape] || SHAPES.wide;
    li.append(el('span', 'chip ' + color, label), el('span', 'dur', hms(t.info.durationS)));
  } else if (t.status === 'error') {
    li.append(el('span', 'chip red', 'Fehler'), el('span', 'dur', '–'));
  } else {
    const c = el('span', 'chip dim');
    c.append(el('span', 'dot pulse'), document.createTextNode('ffprobe'));
    li.append(c, el('span', 'dur', '…'));
  }

  const rm = el('button', 'remove', '×');
  rm.type = 'button';
  rm.title = 'Entfernen';
  rm.setAttribute('aria-label', `${t.name} entfernen`);
  rm.addEventListener('click', () => removeTrack(t.path));
  li.append(rm);
  return li;
}

function renderTracks() {
  const list = $('tracks');
  const focused = document.activeElement && document.activeElement.closest && document.activeElement.closest('.track');
  const focusPath = focused && focused.dataset.path;
  list.replaceChildren(...state.tracks.map(renderTrack));
  if (focusPath) {
    const again = [...list.children].find(li => li.dataset.path === focusPath);
    if (again) again.focus();
  }
  document.querySelector('.content').classList.toggle('has-tracks', state.tracks.length > 0);
  updateSummary();
}

function addPaths(paths) {
  const known = new Set(state.tracks.map(t => t.path.toLowerCase()));
  const fresh = [];
  for (const p of paths) {
    if (known.has(p.toLowerCase())) continue;
    known.add(p.toLowerCase());
    const t = { path: p, name: p.split(/[\\/]/).pop(), status: 'pending' };
    state.tracks.push(t);
    fresh.push(t);
  }
  renderTracks();
  for (const t of fresh) analyze(t);
}

async function addInputs(paths) {
  if (!paths || paths.length === 0) return;
  try {
    addPaths(await invoke('expand_inputs', { paths }));
  } catch (e) {
    console.error('expand_inputs', e);
  }
}

async function analyze(t) {
  try {
    const info = await analyzeQ(() => invoke('analyze_video', { path: t.path }));
    if (!state.tracks.includes(t)) return; // removed meanwhile
    Object.assign(t, { status: 'ok', info, name: info.name || t.name });
    loadThumb(t);
  } catch (e) {
    if (!state.tracks.includes(t)) return;
    t.status = 'error';
    t.error = String(e).split('\n')[0] || 'Analyse fehlgeschlagen';
  }
  renderTracks();
}

async function loadThumb(t) {
  try {
    const url = await thumbQ(() => invoke('thumbnail', { path: t.path }));
    if (!state.tracks.includes(t)) return;
    t.thumb = url;
    const li = [...$('tracks').children].find(x => x.dataset.path === t.path);
    if (li) li.replaceWith(renderTrack(t, state.tracks.indexOf(t)));
  } catch (e) {
    if (IS_TAURI) console.warn('thumbnail', t.path, e);
  }
}

function removeTrack(path) {
  const i = state.tracks.findIndex(t => t.path === path);
  if (i < 0) return;
  state.tracks.splice(i, 1);
  renderTracks();
  const rows = $('tracks').children;
  if (rows.length) rows[Math.min(i, rows.length - 1)].focus();
}

function moveTrack(from, to) {
  if (to < 0 || to >= state.tracks.length || from === to) return;
  const [t] = state.tracks.splice(from, 1);
  state.tracks.splice(to, 0, t);
  renderTracks();
}

const collator = new Intl.Collator('de-CH', { numeric: true, sensitivity: 'base' });
$('sort-name').addEventListener('click', () => {
  state.tracks.sort((a, b) => collator.compare(a.name, b.name));
  renderTracks();
});
$('sort-date').addEventListener('click', () => {
  // Unknown dates go to the end, ties by name.
  const key = t => (t.info && t.info.dateMs) || Infinity;
  state.tracks.sort((a, b) => key(a) - key(b) || collator.compare(a.name, b.name));
  renderTracks();
});
$('clear').addEventListener('click', () => {
  state.tracks = [];
  renderTracks();
});

// Keyboard: Alt+↑/↓ moves, Delete removes.
$('tracks').addEventListener('keydown', ev => {
  const li = ev.target.closest('.track');
  if (!li) return;
  const i = state.tracks.findIndex(t => t.path === li.dataset.path);
  if (ev.altKey && (ev.key === 'ArrowUp' || ev.key === 'ArrowDown')) {
    ev.preventDefault();
    moveTrack(i, i + (ev.key === 'ArrowUp' ? -1 : 1));
  } else if (ev.key === 'Delete') {
    ev.preventDefault();
    removeTrack(li.dataset.path);
  } else if (ev.key === 'ArrowUp' || ev.key === 'ArrowDown') {
    ev.preventDefault();
    const sib = ev.key === 'ArrowUp' ? li.previousElementSibling : li.nextElementSibling;
    if (sib) sib.focus();
  }
});

// Pointer-based reordering. (HTML5 drag & drop is taken over by Tauri's
// native file drop on Windows, so rows are moved with pointer events.)
$('tracks').addEventListener('pointerdown', ev => {
  const row = ev.target.closest('.track');
  if (!row || ev.button !== 0 || ev.target.closest('button')) return;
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
    state.tracks.sort((a, b) => order.indexOf(a.path) - order.indexOf(b.path));
    renderTracks();
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', up);
  window.addEventListener('pointercancel', up);
});

// ------------------------------------------------------------ add videos

async function pickVideos() {
  try {
    await addInputs(await invoke('pick_videos'));
  } catch (e) {
    console.error('pick_videos', e);
  }
}
$('drop').addEventListener('click', pickVideos);
$('drop').addEventListener('keydown', ev => {
  if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); pickVideos(); }
});

const drop = $('drop');
if (IS_TAURI) {
  // Native file drop: the whole window accepts files, the drop zone glows.
  tauri.webview.getCurrentWebview().onDragDropEvent(e => {
    const p = e.payload;
    if (p.type === 'enter' || p.type === 'over') drop.classList.add('dragover');
    else drop.classList.remove('dragover');
    if (p.type === 'drop' && state.tab === 'dvd') addInputs(p.paths);
  });
} else {
  // Browser preview: files have no real paths, use their names.
  ['dragenter', 'dragover'].forEach(n => window.addEventListener(n, ev => { ev.preventDefault(); drop.classList.add('dragover'); }));
  ['dragleave', 'drop'].forEach(n => window.addEventListener(n, ev => { ev.preventDefault(); drop.classList.remove('dragover'); }));
  window.addEventListener('drop', ev => addInputs([...ev.dataTransfer.files].map(f => 'C:\\Videos\\' + f.name)));
}

// --------------------------------------------------------------- summary

let summarySeq = 0;
async function updateSummary() {
  const seq = ++summarySeq;
  const ok = state.tracks.filter(t => t.status === 'ok');
  const pending = state.tracks.filter(t => t.status === 'pending').length;
  const errors = state.tracks.filter(t => t.status === 'error').length;
  const media = $('mediasize').value;
  let s;
  try {
    s = await invoke('dvd_summary', { paths: ok.map(t => t.path), media, aspect: $('aspect').value });
  } catch (e) {
    console.error('dvd_summary', e);
    return;
  }
  if (seq !== summarySeq) return; // a newer update is on its way
  state.summary = s;

  const mediaName = media === 'dvd9' ? 'DVD-9' : 'DVD-5';
  $('total').textContent = hms(s.totalS);
  $('capmedia').textContent = '/ ' + mediaName;
  $('aspect').options[0].text = s.titles ? `Auto (${s.aspect})` : 'Auto';

  const pct = Math.round(s.usedFraction * 100);
  $('meterfill').style.width = Math.min(100, pct) + '%';
  $('meter').classList.toggle('over', !s.fits);
  $('meter').setAttribute('aria-valuenow', String(Math.min(100, pct)));
  $('meter').title = `${pct} % belegt`;

  const fit = $('fit');
  const q = $('quality');
  if (s.titles === 0) {
    setChip(fit, 'dim', pending ? 'analysiere …' : 'leer', pending > 0);
    $('kbps').textContent = '– kbit/s';
    q.textContent = '–';
    q.className = '';
  } else if (!s.fits) {
    setChip(fit, 'red', 'zu lang');
    $('kbps').textContent = media === 'dvd5' ? 'DVD-9 wählen oder kürzen' : 'Titel entfernen';
    q.textContent = 'passt nicht';
    q.className = 'quality-bad';
  } else {
    setChip(fit, pending ? 'dim' : 'green', pending ? `analysiere ${pending} …` : 'passt', pending > 0);
    $('kbps').textContent = `${s.videoKbps.toLocaleString('de-CH')} kbit/s`;
    q.textContent = s.quality.split(' – ')[0];
    q.title = s.quality;
    q.className = s.videoKbps >= 4500 ? 'quality-good' : s.videoKbps >= 3000 ? 'quality-ok' : 'quality-bad';
  }

  // list info + footer preview
  const n = state.tracks.length;
  $('listinfo').textContent = n
    ? `${n} Titel${errors ? ` (${errors} fehlerhaft)` : ''} · Autoplay · ohne Menü`
    : 'Autoplay · ohne Menü';
  for (const id of ['sort-name', 'sort-date', 'clear']) $(id).disabled = n < (id === 'clear' ? 1 : 2);
  renderPlan(s, pending, errors, mediaName);
}

function renderPlan(s, pending, errors, mediaName) {
  const steps = $('steps');
  steps.replaceChildren();
  if (s.titles === 0) {
    $('runlabel').textContent = 'Bereit';
    $('runtitle').textContent = pending ? 'Videos werden analysiert …' : 'Videos hinzufügen, um zu beginnen';
    $('pct').textContent = '–';
    return;
  }
  $('runlabel').textContent = s.fits && !pending && !errors ? 'Bereit · Vorschau der Schritte' : 'Noch nicht bereit';
  const title = $('title').value.trim() || 'DVD';
  $('runtitle').textContent = `${title} · ${s.titles} Titel · ${hms(s.totalS)} → ${mediaName} ${s.aspect}`;
  $('pct').textContent = pending ? `${pending} Video(s) in Analyse`
    : errors ? `${errors} Video(s) nicht lesbar – entfernen`
    : !s.fits ? 'passt nicht auf die Disc' : 'Fortschritt erscheint hier beim Brennen (Stufe 3)';
  const ch = $('chapters').value;
  const items = [
    [`${s.titles} Titel → MPEG-2 PAL ${s.aspect}`, s.videoKbps ? `${s.videoKbps} kbit/s` : ''],
    ['DVD-Struktur (dvdauthor)', ch === '0' ? 'ohne Kapitel' : `Kapitel ${ch} min`],
    ['Image (UDF 1.02) + Brennen', ''],
  ];
  items.forEach(([text, extra], i) => {
    const li = el('li', 'step');
    li.append(el('span', 'icon', String(i + 1)), el('span', 'text', text), el('span', 'mono', extra));
    steps.append(li);
  });
}

for (const id of ['mediasize', 'aspect', 'chapters']) $(id).addEventListener('change', updateSummary);
$('title').addEventListener('input', updateSummary);

// Suggest a DVD-5/9 based on the medium in the drive.
function suggestMediaSize() {
  const m = currentMedia();
  if (m && /DL|DVD-9|Double/i.test(m.kind) && $('mediasize').value === 'dvd5') {
    $('mediasize').value = 'dvd9';
    updateSummary();
  }
}

// ------------------------------------------------------------------ init

refreshDrives().then(suggestMediaSize);
refreshTools();
renderTracks();
invoke('initial_inputs').then(addInputs).catch(e => console.error('initial_inputs', e));
// Media changes (disc inserted/ejected) are picked up by polling.
setInterval(() => { if (!document.hidden) refreshDrives(); }, 4000);
