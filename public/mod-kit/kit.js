// The mod kit (with kit.css): the link between a mod's page and Snowkite around it, and the components a mod is
// built from. Plain custom elements in the page's own DOM (no shadow root), so kit.css and the mod's own CSS reach
// them. Every component takes its data as a JSON attribute or as a property of the same name, and draws again when
// either changes or when its width does. See GUIDE.md (the CLAUDE.md of the mods folder) for how to use them.
(() => {
  'use strict';
  const host = window.parent !== window ? window.parent : null;
  const root = document.documentElement;
  let language = navigator.language || 'en';

  // ── Snowkite around the page ──
  const watchers = new Map(); // name -> Set of functions
  const latest = new Map(); // name -> last value
  const refreshers = new Set();
  let envAsked = [];
  // an agent acted through the mod: what the page shows of its service has changed
  const ACTED = 'atrium-acted';
  const refreshAll = () => Promise.allSettled([...refreshers].map(async (refresh) => refresh()));
  let themed;
  const ready = new Promise((resolve) => { themed = resolve; });
  const say = (message) => host?.postMessage({ openSpace: message.kind, ...message }, '*');
  addEventListener('message', (event) => {
    const message = event.data;
    if (event.source !== host || !message || typeof message.openSpace !== 'string') return;
    if (message.openSpace === 'theme') {
      for (const [name, value] of Object.entries(message.vars ?? {})) root.style.setProperty(name, value);
      if (message.style) root.dataset.windowStyle = message.style;
      if (message.language) { language = message.language; root.lang = language; }
      root.toggleAttribute('data-reduced-motion', !!message.reducedMotion);
      themed();
      dispatchEvent(new Event('os:theme'));
    }
    if (message.openSpace === 'data') {
      if (message.name === 'connection') account = `${message.value?.through} ${String(message.value?.at ?? '').replace(/^\d+ /, '')}`;
      latest.set(message.name, message.value);
      for (const heard of watchers.get(message.name) ?? []) heard(message.value);
    }
    if (message.openSpace === 'env') {
      const asked = envAsked;
      envAsked = [];
      for (const resolve of asked) resolve({ ...(message.env ?? {}) });
    }
    // the window's refresh button turns until every refresh is done (a function may return a promise)
    if (message.openSpace === 'refresh') refreshAll().then(() => say({ kind: 'refreshed' }));
    if (message.openSpace === 'store' && message.name === ACTED) refreshAll();
    else if (message.openSpace === 'store') heardStored(message.name, message.value ?? null);
    if (message.openSpace === 'answer') {
      const { answer } = message, asked = calls.get(message.call);
      calls.delete(message.call);
      if (answer.ok) asked?.resolve(answer.value);
      else asked?.reject(Object.assign(new Error(answer.message), { reason: answer.reason, fields: answer.fields ?? [] }));
    }
  });
  // alone in a tab (opened by hand, or a test): the classic look, and no data
  if (!host) themed();

  /** Calls `heard` with what Snowkite knows under `name` now, and each time it changes. Returns what stops it. */
  function watch(name, heard) {
    const known = watchers.get(name) ?? new Set();
    watchers.set(name, known);
    known.add(heard);
    if (latest.has(name)) heard(latest.get(name));
    if (known.size === 1) say({ kind: 'watch', name });
    return () => { known.delete(heard); if (!known.size) { watchers.delete(name); latest.delete(name); say({ kind: 'unwatch', name }); } };
  }
  /** What Snowkite knows under `name` right now (null outside Snowkite). */
  const data = (name) => new Promise((resolve) => {
    if (!host) { resolve(null); return; }
    const stop = watch(name, (value) => { queueMicrotask(() => stop()); resolve(value); });
  });
  /** The variables the user gave the mod in its settings ({ NAME: value }), read again at each call ({} outside Snowkite). */
  const env = () => new Promise((resolve) => {
    if (!host) { resolve({}); return; }
    envAsked.push(resolve);
    say({ kind: 'env' });
  });
  /**
   * Calls `refresh` when the window refreshes the mod (its ↻ button, or the pace set in its settings), instead of
   * loading the page again; the button turns until the promise `refresh` returns settles. Returns what stops it.
   */
  function onRefresh(refresh) {
    refreshers.add(refresh);
    if (refreshers.size === 1) say({ kind: 'refreshable', on: true, replies: true });
    return () => { refreshers.delete(refresh); if (!refreshers.size) say({ kind: 'refreshable', on: false }); };
  }
  /** Starts the trigger named in the mod's mod.json ("trigger"), once the user confirmed it in Snowkite. */
  const runTrigger = () => say({ kind: 'run-trigger' });
  /** Launches the pipeline named in the mod's mod.json ("pipeline") on `task`, once the user confirmed it in Snowkite; watch('pipeline') then follows it. */
  const launchPipeline = (task) => say({ kind: 'launch-pipeline', task: String(task) });
  /** Opens Snowkite's dialog that connects the mod to the service named in its mod.json ("connection"); watch('connection') then says it. */
  const connect = () => say({ kind: 'connect' });
  // the calls waiting for their answer, by number
  const calls = new Map();
  let called = 0;
  /**
   * Asks the mod's service for `operation` through Snowkite (Jira, and Sentry when `through` is 'account'). Rejects with an Error whose `reason` is
   * 'disconnected' (nobody is connected, or the service refuses the key) or 'failed'.
   */
  const call = (operation, args = {}) => new Promise((resolve, reject) => {
    if (!host) { reject(Object.assign(new Error('Snowkite'), { reason: 'disconnected' })); return; }
    const id = String(++called);
    calls.set(id, { resolve, reject });
    say({ kind: 'call', call: id, operation, args });
  });
  // the files of mod.json ("files"), outside the mod's folder: the version of each as last read or saved, by name
  const versions = new Map();
  const noAccess = (error) => {
    if (error.reason === 'disconnected') error.reason = 'not-allowed';
    throw error;
  };
  const files = {
    /**
     * The text of the file named `name`, null when it is not there yet. Rejects with an Error whose `reason` is
     * 'not-allowed' (the user has not allowed it in Snowkite) or 'failed'.
     */
    async read(name) {
      const { text, version } = await call('file-read', { name }).catch(noAccess);
      versions.set(name, version);
      return text;
    },
    /**
     * Saves `text` in the file named `name`. A file that changed since it was last read or saved is not written over:
     * rejects with `reason` 'changed' and `text`, the file as it is now.
     */
    async write(name, text) {
      const answer = await call('file-write', { name, text, version: versions.get(name) ?? '' }).catch(noAccess);
      versions.set(name, answer.version);
      if (answer.saved) return;
      const message = language.startsWith('fr') ? 'Le fichier a changé depuis sa lecture.' : 'The file changed since it was read.';
      throw Object.assign(new Error(message), { reason: 'changed', text: answer.text });
    },
  };
  /** Opens Snowkite's new session with `text` written in its field: the user picks the folder and sends it, or not. `ticket`: { key, title, url }, what it is for; `folder`: the one picked to begin with. */
  const draftSession = (text, { ticket, folder } = {}) => say({ kind: 'draft-session', text: String(text), ...(folder ? { folder: String(folder) } : {}), ...(ticket ? { ticket: { key: String(ticket.key ?? ''), title: String(ticket.title ?? ''), url: String(ticket.url ?? '') } } : {}) });
  /** Shows a session of `watch('sessions')`, by its `id`. */
  const openSession = (id) => say({ kind: 'open-session', id: String(id) });
  // what the page saves, kept by Snowkite in the mod's folder (in memory alone outside Snowkite)
  const storeAsked = new Map(); // name -> resolve functions
  const storeWatchers = new Map(); // name -> Set of functions
  const alone = new Map();
  function heardStored(name, value) {
    const asked = storeAsked.get(name) ?? [];
    storeAsked.delete(name);
    for (const resolve of asked) resolve(value);
    for (const heard of storeWatchers.get(name) ?? []) heard(value);
  }
  const store = {
    /** The JSON value saved under `name` (letters, digits, "-" and "_"), null when nothing was. */
    get: (name) => new Promise((resolve) => {
      if (!host) { resolve(alone.get(name) ?? null); return; }
      storeAsked.set(name, [...(storeAsked.get(name) ?? []), resolve]);
      say({ kind: 'store-get', name });
    }),
    /** Saves `value` (JSON, 256 KB at most) under `name`: it is there after the window closes, and in every window of the mod. */
    set(name, value) {
      const copy = JSON.parse(JSON.stringify(value ?? null));
      if (!host) { alone.set(name, copy); for (const heard of storeWatchers.get(name) ?? []) heard(copy); return; }
      say({ kind: 'store-set', name, value: copy });
    },
    /** Calls `heard` with the value saved under `name`, then each time a window of the mod saves another. Returns what stops it. */
    watch(name, heard) {
      const known = storeWatchers.get(name) ?? new Set();
      storeWatchers.set(name, known);
      known.add(heard);
      void store.get(name).then((value) => { if (known.has(heard)) heard(value); });
      return () => { known.delete(heard); };
    },
  };
  const LAST = 'last-data';
  const MOST_KEPT = 256 * 1024;
  let account = '';
  const last = {
    /** What the page last showed for the account it is connected to: { value, at }, null when nothing. */
    async get() {
      const kept = await store.get(LAST);
      return kept?.account === account ? { value: kept.value, at: kept.at } : null;
    },
    /** Keeps `value` for the next opening. False when it is too big: nothing is kept then. */
    set(value) {
      const kept = { account, at: new Date().toISOString(), value };
      const fits = JSON.stringify(kept).length <= MOST_KEPT;
      store.set(LAST, fits ? kept : null);
      return fits;
    },
  };
  /** A JSON file of the mod's own folder ("data/sales.json"), read fresh. */
  async function json(file) {
    const answer = await fetch(new URL(file, document.baseURI), { cache: 'no-store' });
    if (!answer.ok) throw new Error(`${file}: ${answer.status}`);
    return answer.json();
  }

  // ── words and numbers ──
  const number = (value, options) => new Intl.NumberFormat(language, { maximumFractionDigits: Math.abs(value) < 100 ? 1 : 0, ...options }).format(value);
  const format = {
    number,
    /** 1284 -> "1,3 k" */
    compact: (value) => number(value, { notation: 'compact', maximumFractionDigits: 1 }),
    money: (value, currency = 'USD') => number(value, { style: 'currency', currency, currencyDisplay: 'narrowSymbol', maximumFractionDigits: Math.abs(value) < 100 ? 2 : 0 }),
    /** 0.62 -> "62 %" */
    percent: (value) => number(value, { style: 'percent', maximumFractionDigits: 0 }),
    /** a date or a time in ms -> "il y a 4 min" */
    ago(when) {
      const seconds = Math.min(0, (new Date(when).getTime() - Date.now()) / 1000);
      const relative = new Intl.RelativeTimeFormat(language, { numeric: 'auto', style: 'short' });
      for (const [unit, size] of [['day', 86400], ['hour', 3600], ['minute', 60]]) if (Math.abs(seconds) >= size) return relative.format(Math.round(seconds / size), unit);
      return relative.format(Math.round(seconds), 'second');
    },
    /** minutes -> "2 h 05" */
    duration(minutes) {
      const whole = Math.round(minutes);
      return whole < 60 ? `${whole} min` : `${Math.floor(whole / 60)} h ${String(whole % 60).padStart(2, '0')}`;
    },
    date: (when, options = { day: 'numeric', month: 'short' }) => new Intl.DateTimeFormat(language, options).format(new Date(when)),
  };

  // ── icons ──
  // from Lucide (lucide.dev, ISC): a path as its `d`, any other shape as [tag, attributes]
  const LUCIDE = {
    "chevron-right": ["m9 18 6-6-6-6"],
    "chevron-left": ["m15 18-6-6 6-6"],
    "chevron-down": ["m6 9 6 6 6-6"],
    "chevron-up": ["m18 15-6-6-6 6"],
    "chevrons-up": ["m17 11-5-5-5 5", "m17 18-5-5-5 5"],
    "equal": [["line", {"x1": "5", "x2": "19", "y1": "9", "y2": "9"}], ["line", {"x1": "5", "x2": "19", "y1": "15", "y2": "15"}]],
    "arrow-right": ["M5 12h14", "m12 5 7 7-7 7"],
    "arrow-up": ["m5 12 7-7 7 7", "M12 19V5"],
    "arrow-down": ["M12 5v14", "m19 12-7 7-7-7"],
    "arrow-up-right": ["M7 7h10v10", "M7 17 17 7"],
    "check": ["M20 6 9 17l-5-5"],
    "x": ["M18 6 6 18", "m6 6 12 12"],
    "plus": ["M5 12h14", "M12 5v14"],
    "minus": ["M5 12h14"],
    "play": ["M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"],
    "pause": [["rect", {"x": "14", "y": "3", "width": "5", "height": "18", "rx": "1"}], ["rect", {"x": "5", "y": "3", "width": "5", "height": "18", "rx": "1"}]],
    "refresh-cw": ["M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8", "M21 3v5h-5", "M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16", "M8 16H3v5"],
    "external-link": ["M15 3h6v6", "M10 14 21 3", "M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"],
    "ellipsis": [["circle", {"cx": "12", "cy": "12", "r": "1"}], ["circle", {"cx": "19", "cy": "12", "r": "1"}], ["circle", {"cx": "5", "cy": "12", "r": "1"}]],
    "search": ["m21 21-4.34-4.34", ["circle", {"cx": "11", "cy": "11", "r": "8"}]],
    "send": ["M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.496.496 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11z", "m21.854 2.147-10.94 10.939"],
    "copy": [["rect", {"width": "14", "height": "14", "x": "8", "y": "8", "rx": "2", "ry": "2"}], "M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"],
    "pencil": ["M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z", "m15 5 4 4"],
    "trash-2": ["M10 11v6", "M14 11v6", "M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6", "M3 6h18", "M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"],
    "undo-2": ["M9 14 4 9l5-5", "M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11"],
    "link": ["M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71", "M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"],
    "star": ["M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z"],
    "heart": ["M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5"],
    "bell": ["M10.268 21a2 2 0 0 0 3.464 0", "M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326"],
    "calendar": ["M8 2v3", "M16 2v3", ["rect", {"x": "3", "y": "3", "width": "18", "height": "18", "rx": "2"}], "M3 9h18"],
    "clock": [["circle", {"cx": "12", "cy": "12", "r": "10"}], "M12 6v6l4 2"],
    "timer": [["line", {"x1": "10", "x2": "14", "y1": "2", "y2": "2"}], ["line", {"x1": "12", "x2": "15", "y1": "14", "y2": "11"}], ["circle", {"cx": "12", "cy": "14", "r": "8"}]],
    "globe": [["circle", {"cx": "12", "cy": "12", "r": "10"}], "M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20", "M2 12h20"],
    "shield": ["M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"],
    "shield-check": ["M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z", "m9 12 2 2 4-4"],
    "bug": ["M12 20v-9", "M14 7a4 4 0 0 1 4 4v3a6 6 0 0 1-12 0v-3a4 4 0 0 1 4-4z", "M14.12 3.88 16 2", "M21 21a4 4 0 0 0-3.81-4", "M21 5a4 4 0 0 1-3.55 3.97", "M22 13h-4", "M3 21a4 4 0 0 1 3.81-4", "M3 5a4 4 0 0 0 3.55 3.97", "M6 13H2", "m8 2 1.88 1.88", "M9 7.13V6a3 3 0 1 1 6 0v1.13"],
    "key": ["m2 21 9.6-9.6", "m7.5 15.5 2.3 2.3a1 1 0 0 1 0 1.4l-2.1 2.1a1 1 0 0 1-1.4 0L4 19", ["circle", {"cx": "15.5", "cy": "7.5", "r": "5.5"}]],
    "lock": [["rect", {"width": "18", "height": "11", "x": "3", "y": "11", "rx": "2", "ry": "2"}], "M7 11V7a5 5 0 0 1 10 0v4"],
    "mail": ["m22 7-8.991 5.727a2 2 0 0 1-2.009 0L2 7", ["rect", {"x": "2", "y": "4", "width": "20", "height": "16", "rx": "2"}]],
    "message-circle": ["M2.992 16.342a2 2 0 0 1 .094 1.167l-1.065 3.29a1 1 0 0 0 1.236 1.168l3.413-.998a2 2 0 0 1 1.099.092 10 10 0 1 0-4.777-4.719"],
    "messages-square": ["M16 10a2 2 0 0 1-2 2H6.828a2 2 0 0 0-1.414.586l-2.202 2.202A.71.71 0 0 1 2 14.286V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z", "M20 9a2 2 0 0 1 2 2v10.286a.71.71 0 0 1-1.212.502l-2.202-2.202A2 2 0 0 0 17.172 19H10a2 2 0 0 1-2-2v-1"],
    "file-text": ["M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z", "M14 2v5a1 1 0 0 0 1 1h5", "M10 9H8", "M16 13H8", "M16 17H8"],
    "folder": ["M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"],
    "image": [["rect", {"width": "18", "height": "18", "x": "3", "y": "3", "rx": "2", "ry": "2"}], ["circle", {"cx": "9", "cy": "9", "r": "2"}], "m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"],
    "video": ["m16 13 5.223 3.482a.5.5 0 0 0 .777-.416V7.87a.5.5 0 0 0-.752-.432L16 10.5", ["rect", {"x": "2", "y": "6", "width": "14", "height": "12", "rx": "2"}]],
    "music": ["M9 18V5l12-2v13", ["circle", {"cx": "6", "cy": "18", "r": "3"}], ["circle", {"cx": "18", "cy": "16", "r": "3"}]],
    "book-open": ["M12 5v16", "M20.001 19A2 2 0 0022 17V5a2 2 0 00-1.999-2L16 3.002A5 5 0 0012 5a5 5 0 00-4-2H4a2 2 0 00-2 2v12a2 2 0 001.999 2H8a5 5 0 014 2 5 5 0 014-2z"],
    "code-xml": ["m18 16 4-4-4-4", "m6 8-4 4 4 4", "m14.5 4-5 16"],
    "terminal": ["M12 19h8", "m4 17 6-6-6-6"],
    "server": [["rect", {"width": "20", "height": "8", "x": "2", "y": "2", "rx": "2", "ry": "2"}], ["rect", {"width": "20", "height": "8", "x": "2", "y": "14", "rx": "2", "ry": "2"}], ["line", {"x1": "6", "x2": "6.01", "y1": "6", "y2": "6"}], ["line", {"x1": "6", "x2": "6.01", "y1": "18", "y2": "18"}]],
    "database": [["ellipse", {"cx": "12", "cy": "5", "rx": "9", "ry": "3"}], "M3 5V19A9 3 0 0 0 21 19V5", "M3 12A9 3 0 0 0 21 12"],
    "cpu": ["M12 20v2", "M12 2v2", "M17 20v2", "M17 2v2", "M2 12h2", "M2 17h2", "M2 7h2", "M20 12h2", "M20 17h2", "M20 7h2", "M7 20v2", "M7 2v2", ["rect", {"x": "4", "y": "4", "width": "16", "height": "16", "rx": "2"}], ["rect", {"x": "8", "y": "8", "width": "8", "height": "8", "rx": "1"}]],
    "eye": ["M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0", ["circle", {"cx": "12", "cy": "12", "r": "3"}]],
    "flask-conical": ["M14 2v6a2 2 0 0 0 .245.96l5.51 10.08A2 2 0 0 1 18 22H6a2 2 0 0 1-1.755-2.96l5.51-10.08A2 2 0 0 0 10 8V2", "M6.453 15h11.094", "M8.5 2h7"],
    "git-branch": ["M15 6a9 9 0 0 0-9 9V3", ["circle", {"cx": "18", "cy": "6", "r": "3"}], ["circle", {"cx": "6", "cy": "18", "r": "3"}]],
    "git-merge": [["circle", {"cx": "18", "cy": "18", "r": "3"}], ["circle", {"cx": "6", "cy": "6", "r": "3"}], "M6 21V9a9 9 0 0 0 9 9"],
    "git-pull-request": [["circle", {"cx": "18", "cy": "18", "r": "3"}], ["circle", {"cx": "6", "cy": "6", "r": "3"}], "M13 6h3a2 2 0 0 1 2 2v7", ["line", {"x1": "6", "x2": "6", "y1": "9", "y2": "21"}]],
    "git-pull-request-draft": [["circle", {"cx": "18", "cy": "18", "r": "3"}], ["circle", {"cx": "6", "cy": "6", "r": "3"}], "M18 6V5", "M18 11v-1", ["line", {"x1": "6", "x2": "6", "y1": "9", "y2": "21"}]],
    "circle-dot": [["circle", {"cx": "12", "cy": "12", "r": "1"}], ["circle", {"cx": "12", "cy": "12", "r": "10"}]],
    "rocket": ["M12 15v5s3.03-.55 4-2c1.08-1.62 0-5 0-5", "M4.5 16.5c-1.5 1.26-2 5-2 5s3.74-.5 5-2c.71-.84.7-2.13-.09-2.91a2.18 2.18 0 0 0-2.91-.09", "M9 12a22 22 0 0 1 2-3.95A12.88 12.88 0 0 1 22 2c0 2.72-.78 7.5-6 11a22.4 22.4 0 0 1-4 2z", "M9 12H4s.55-3.03 2-4c1.62-1.08 5 .05 5 .05"],
    "package": ["M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z", "M12 22V12", ["polyline", {"points": "3.29 7 12 12 20.71 7"}], "m7.5 4.27 9 5.15"],
    "workflow": [["rect", {"width": "8", "height": "8", "x": "3", "y": "3", "rx": "2"}], "M7 11v4a2 2 0 0 0 2 2h4", ["rect", {"width": "8", "height": "8", "x": "13", "y": "13", "rx": "2"}]],
    "bot": ["M12 8V4H8", ["rect", {"width": "16", "height": "12", "x": "4", "y": "8", "rx": "2"}], "M2 14h2", "M20 14h2", "M15 13v2", "M9 13v2"],
    "user": ["M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2", ["circle", {"cx": "12", "cy": "7", "r": "4"}]],
    "users": ["M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2", "M16 3.128a4 4 0 0 1 0 7.744", "M22 21v-2a4 4 0 0 0-3-3.87", ["circle", {"cx": "9", "cy": "7", "r": "4"}]],
    "crown": ["M11.562 3.266a.5.5 0 0 1 .876 0L15.39 8.87a1 1 0 0 0 1.516.294L21.183 5.5a.5.5 0 0 1 .798.519l-2.834 10.246a1 1 0 0 1-.956.734H5.81a1 1 0 0 1-.957-.734L2.02 6.02a.5.5 0 0 1 .798-.519l4.276 3.664a1 1 0 0 0 1.516-.294z", "M5 21h14"],
    "building-2": ["M10 12h4", "M10 8h4", "M14 21v-3a2 2 0 0 0-4 0v3", "M6 10H4a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-2", "M6 21V5a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v16"],
    "briefcase": ["M16 20V4a2 2 0 0 0-2-2h-4a2 2 0 0 0-2 2v16", ["rect", {"width": "20", "height": "14", "x": "2", "y": "6", "rx": "2"}]],
    "map-pin": ["M20 10c0 4.993-5.539 10.193-7.399 11.799a1 1 0 0 1-1.202 0C9.539 20.193 4 14.993 4 10a8 8 0 0 1 16 0", ["circle", {"cx": "12", "cy": "10", "r": "3"}]],
    "coins": ["M13.744 17.736a6 6 0 1 1-7.48-7.48", "M15 6h1v4", "m6.134 14.768.866-.5 2 3.464", ["circle", {"cx": "16", "cy": "8", "r": "6"}]],
    "credit-card": [["rect", {"width": "20", "height": "14", "x": "2", "y": "5", "rx": "2"}], ["line", {"x1": "2", "x2": "22", "y1": "10", "y2": "10"}], "M6 14h2"],
    "shopping-cart": ["m2.05 2.05 1.099-.028a1 1 0 0 1 1.008.815l2.69 14.347A1 1 0 0 0 7.83 18H18", "M4.563 5h16.435a1 1 0 0 1 .981 1.204l-1.026 6.226A2 2 0 0 1 18.962 14H6.25", ["circle", {"cx": "18", "cy": "20", "r": "2"}], ["circle", {"cx": "8", "cy": "20", "r": "2"}]],
    "trending-up": ["M16 7h6v6", "m22 7-8.5 8.5-5-5L2 17"],
    "trending-down": ["M16 17h6v-6", "m22 17-8.5-8.5-5 5L2 7"],
    "gauge": ["m12 14 4-4", "M3.34 19a10 10 0 1 1 17.32 0"],
    "trophy": ["M10 14.66V17a1 1 0 0 1-1 1 2 2 0 0 0-2 2v2", "M14 14.66V17a1 1 0 0 0 1 1 2 2 0 0 1 2 2v2", "M17.916 10H19.5A2.5 2.5 0 0 0 22 7.5V5a1 1 0 0 0-1-1h-3", "M4 22h16", "M6 9a6 6 0 0 0 12 0V3a1 1 0 0 0-1-1H7a1 1 0 0 0-1 1z", "M6.084 10H4.5A2.5 2.5 0 0 1 2 7.5V5a1 1 0 0 1 1-1h3"],
    "target": [["circle", {"cx": "12", "cy": "12", "r": "10"}], ["circle", {"cx": "12", "cy": "12", "r": "6"}], ["circle", {"cx": "12", "cy": "12", "r": "2"}]],
    "flag": ["M4 22V4a1 1 0 0 1 .4-.8A6 6 0 0 1 8 2c3 0 5 2 7.333 2q2 0 3.067-.8A1 1 0 0 1 20 4v10a1 1 0 0 1-.4.8A6 6 0 0 1 16 16c-3 0-5-2-8-2a6 6 0 0 0-4 1.528"],
    "tag": ["M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z", ["circle", {"cx": "7.5", "cy": "7.5", "r": ".5", "fill": "currentColor"}]],
    "list": ["M3 5h.01", "M3 12h.01", "M3 19h.01", "M8 5h13", "M8 12h13", "M8 19h13"],
    "list-checks": ["M13 5h8", "M13 12h8", "M13 19h8", "m3 17 2 2 4-4", "m3 7 2 2 4-4"],
    "layout-grid": [["rect", {"width": "7", "height": "7", "x": "3", "y": "3", "rx": "1"}], ["rect", {"width": "7", "height": "7", "x": "14", "y": "3", "rx": "1"}], ["rect", {"width": "7", "height": "7", "x": "14", "y": "14", "rx": "1"}], ["rect", {"width": "7", "height": "7", "x": "3", "y": "14", "rx": "1"}]],
    "notebook-pen": ["M13.4 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-7.4", "M2 6h4", "M2 10h4", "M2 14h4", "M2 18h4", "M21.378 5.626a1 1 0 1 0-3.004-3.004l-5.01 5.012a2 2 0 0 0-.506.854l-.837 2.87a.5.5 0 0 0 .62.62l2.87-.837a2 2 0 0 0 .854-.506z"],
    "lightbulb": ["M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5", "M9 18h6", "M10 22h4"],
    "sparkles": ["M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z", "M20 2v4", "M22 4h-4", ["circle", {"cx": "4", "cy": "20", "r": "2"}]],
    "circle-check": [["circle", {"cx": "12", "cy": "12", "r": "10"}], "m16 9-5.5 5.5L8 12"],
    "circle-x": [["circle", {"cx": "12", "cy": "12", "r": "10"}], "m15 9-6 6", "m9 9 6 6"],
    "circle-alert": [["circle", {"cx": "12", "cy": "12", "r": "10"}], ["line", {"x1": "12", "x2": "12", "y1": "8", "y2": "12"}], ["line", {"x1": "12", "x2": "12.01", "y1": "16", "y2": "16"}]],
    "triangle-alert": ["m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3", "M12 9v4", "M12 17h.01"],
    "circle-dashed": ["M10.1 2.182a10 10 0 0 1 3.8 0", "M13.9 21.818a10 10 0 0 1-3.8 0", "M17.609 3.721a10 10 0 0 1 2.69 2.7", "M2.182 13.9a10 10 0 0 1 0-3.8", "M20.279 17.609a10 10 0 0 1-2.7 2.69", "M21.818 10.1a10 10 0 0 1 0 3.8", "M3.721 6.391a10 10 0 0 1 2.7-2.69", "M6.391 20.279a10 10 0 0 1-2.69-2.7"],
    "info": [["circle", {"cx": "12", "cy": "12", "r": "10"}], "M12 16v-4", "M12 8h.01"],
    "hand": ["M18 11V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2", "M14 10V4a2 2 0 0 0-2-2a2 2 0 0 0-2 2v2", "M10 10.5V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2v8", "M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15"],
    "smartphone": [["rect", {"width": "14", "height": "20", "x": "5", "y": "2", "rx": "2", "ry": "2"}], "M12 18h.01"],
    "monitor": [["rect", {"width": "20", "height": "14", "x": "2", "y": "3", "rx": "2"}], ["line", {"x1": "8", "x2": "16", "y1": "21", "y2": "21"}], ["line", {"x1": "12", "x2": "12", "y1": "17", "y2": "21"}]],
    "download": ["M12 15V3", "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4", "m7 10 5 5 5-5"],
    "upload": ["M12 3v12", "m17 8-5-5-5 5", "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"],
    "settings": ["M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915", ["circle", {"cx": "12", "cy": "12", "r": "3"}]],
    "zap": ["M15.914 4a1.5 1.5 0 00-2.474-1.561l-9 9A1.5 1.5 0 005.5 14h4.002a.5.5 0 01.471.666L8.086 20a1.5 1.5 0 002.475 1.56l9-9A1.5 1.5 0 0018.5 10h-3.997a.5.5 0 01-.472-.667z"],
  };

  // ── drawing helpers ──
  const SVG = 'http://www.w3.org/2000/svg';
  /** An element with its attributes and children: h('span', { class: 'x' }, 'text', other). */
  function h(tag, attributes = {}, ...children) {
    const svg = ['svg', 'path', 'line', 'rect', 'circle', 'text', 'g', 'polyline', 'polygon', 'ellipse'].includes(tag);
    const element = svg ? document.createElementNS(SVG, tag) : document.createElement(tag);
    for (const [name, value] of Object.entries(attributes)) if (value !== null && value !== undefined && value !== false) element.setAttribute(name, value === true ? '' : String(value));
    for (const child of children.flat()) if (child !== null && child !== undefined && child !== false) element.append(child);
    return element;
  }
  /** The icon `name` (a Lucide name of the list above) in the text colour around it. */
  const icon = (name) => h('svg', { class: 'os-icon', viewBox: '0 0 24 24', 'aria-hidden': 'true' },
    (LUCIDE[name] ?? LUCIDE['circle-dashed']).map((shape) => (typeof shape === 'string' ? h('path', { d: shape }) : h(shape[0], shape[1]))));
  const TONES = ['good', 'warn', 'bad', 'info', 'idle'];
  /** A colour given as a tone, a series number (1 to 8) or any CSS colour, as a CSS value. */
  const colour = (value) => (value === null || value === undefined || value === '' ? null : TONES.includes(value) ? `var(--tone-${value})` : /^[1-8]$/.test(String(value)) ? `var(--series-${value})` : String(value));
  /** The same series colour for the same name, always. */
  const colourOf = (name) => series([...String(name)].reduce((sum, letter) => (sum * 31 + letter.codePointAt(0)) >>> 0, 7));
  const pen = document.createElement('canvas').getContext('2d');
  const textWidth = (text) => {
    pen.font = `11px ${getComputedStyle(root).getPropertyValue('--font-ui') || 'sans-serif'}`;
    return pen.measureText(text).width;
  };
  function shorten(text, room) {
    if (textWidth(text) <= room) return text;
    let kept = text;
    while (kept.length > 1 && textWidth(`${kept.trimEnd()}…`) > room) kept = kept.slice(0, -1);
    return `${kept.trimEnd()}…`;
  }
  const nothing = () => (language.startsWith('fr') ? 'Rien à afficher' : 'Nothing to show');
  const series = (index) => `var(--series-${(index % 8) + 1})`;
  /** Round steps for an axis from 0 to at least `max`: [0, 10, 20, 30]. */
  function steps(max, count = 3) {
    if (!(max > 0)) return [0, 1];
    const rough = max / count, power = 10 ** Math.floor(Math.log10(rough));
    const step = [1, 2, 2.5, 5, 10].map((unit) => unit * power).find((unit) => unit >= rough);
    const ticks = [];
    for (let tick = 0; tick < max + step - 1e-9; tick += step) ticks.push(Number(tick.toFixed(10)));
    return ticks;
  }

  /**
   * The base of every component: reads its data from JSON attributes or properties, draws when connected and again
   * when its data or its width changes. `fields` are the attributes that hold JSON.
   */
  class Part extends HTMLElement {
    static fields = [];
    static get observedAttributes() { return this.watched ?? []; }
    #given = {};
    #drawing = false;
    #watching = null;
    connectedCallback() {
      // a property set before the element was defined
      for (const field of this.constructor.fields) if (Object.hasOwn(this, field)) { const value = this[field]; delete this[field]; this[field] = value; }
      if (this.constructor.resizes) { this.#watching = new ResizeObserver(() => this.redraw()); this.#watching.observe(this); }
      this.redraw();
    }
    disconnectedCallback() { this.#watching?.disconnect(); }
    attributeChangedCallback() { if (this.isConnected) this.redraw(); }
    /** The data of `field`: the property when set, else the attribute read as JSON, else `fallback`. */
    read(field, fallback) {
      if (field in this.#given) return this.#given[field] ?? fallback;
      const raw = this.getAttribute(field);
      if (raw === null) return fallback;
      try { return JSON.parse(raw); } catch { return fallback; }
    }
    has(field) { return field in this.#given || this.hasAttribute(field); }
    empty(...fields) {
      const text = this.getAttribute('empty') ?? (fields.some((field) => this.has(field)) ? nothing() : '');
      this.fill(h('os-empty', { text }));
    }
    give(field, value) { this.#given[field] = value; if (this.isConnected) this.redraw(); }
    /** Its children replaced by these, the empty ones (null, false, '') left out. */
    fill(...children) { this.replaceChildren(...children.flat().filter((child) => child !== null && child !== undefined && child !== false && child !== '')); }
    redraw() {
      if (this.#drawing) return;
      this.#drawing = true;
      queueMicrotask(() => { this.#drawing = false; if (this.isConnected) this.draw(); });
    }
    draw() {}
  }
  /** Defines a component: its tag, the attributes that redraw it, its JSON fields (also properties). */
  function define(tag, { attributes = [], fields = [], resizes = false }, Kind) {
    Kind.fields = fields;
    Kind.watched = [...attributes, ...fields];
    Kind.resizes = resizes;
    for (const field of fields) Object.defineProperty(Kind.prototype, field, { get() { return this.read(field); }, set(value) { this.give(field, value); }, configurable: true });
    customElements.define(tag, Kind);
  }

  // <os-stat label="30 jours" value="1 284 $" delta="+18 %" tone="good" hint="…" size="large">
  define('os-stat', { attributes: ['label', 'value', 'delta', 'tone', 'hint'] }, class extends Part {
    draw() {
      const delta = this.getAttribute('delta'), label = this.getAttribute('label') ?? '', value = this.getAttribute('value') ?? '-';
      this.fill(
        h('span', { class: 'os-stat__label', title: label }, label),
        h('span', { class: 'os-stat__value' }, h('span', { class: 'os-stat__number', title: value }, value), delta && h('span', { class: 'os-stat__delta', 'data-tone': this.getAttribute('tone') }, delta)),
        this.getAttribute('hint') && h('span', { class: 'os-stat__hint' }, this.getAttribute('hint')),
      );
    }
  });
  customElements.define('os-stats', class extends HTMLElement {});
  customElements.define('os-row', class extends HTMLElement {});

  // <os-section title="Par app"> … </os-section>: a title over what it holds; action="…" puts a word at its right
  define('os-section', { attributes: ['title', 'action'] }, class extends Part {
    draw() {
      this.querySelector(':scope > .os-title')?.remove();
      const title = this.getAttribute('title');
      if (title) this.prepend(h('div', { class: 'os-title' }, h('span', { title }, title), this.getAttribute('action') && h('span', {}, this.getAttribute('action'))));
    }
  });

  /** The shared frame of the line and bar charts: the axis, the grid, and the tooltip that follows the pointer. */
  class Chart extends Part {
    frame(count, max, labels, paint, tip) {
      const width = Math.max(120, this.clientWidth), fixed = Number(this.getAttribute('height')), base = fixed || (width < 300 ? 110 : 150);
      const box = h('div', { class: 'os-chart', 'data-fixed': !!fixed, style: `--chart-base:${base}px` });
      this.fill(box);
      const height = box.clientHeight || base;
      const unit = this.getAttribute('unit') ?? '';
      const ticks = steps(max, height > 240 ? 5 : 3), top = ticks[ticks.length - 1];
      const text = (value) => `${format.compact(value)}${unit ? ` ${unit}` : ''}`;
      const left = Math.ceil(Math.max(...ticks.map((tick) => textWidth(text(tick))))) + 8, bottom = labels.length ? 16 : 4;
      const longest = Math.max(1, ...labels.map((label) => textWidth(String(label)))), named = this.banded && (width - left) / count >= 36 && longest > 64;
      const right = this.banded && !named ? Math.max(4, Math.ceil((Math.min(longest, 96) - (width - left) / count) / 2) + 2) : 4;
      const plot = { left, top: 6, width: width - left - right, height: height - 6 - bottom };
      const y = (value) => plot.top + plot.height - (value / top) * plot.height;
      const svg = h('svg', { viewBox: `0 0 ${width} ${height}`, role: 'img', 'aria-label': this.getAttribute('label') ?? '' });
      for (const tick of ticks) svg.append(h('line', { class: 'os-chart__grid', x1: plot.left, x2: plot.left + plot.width, y1: y(tick), y2: y(tick) }), h('text', { class: 'os-chart__axis', x: plot.left - 6, y: y(tick) + 4, 'text-anchor': 'end' }, text(tick)));
      // as many labels as fit: the first, the last, and some between; long names under wide bars are cut instead
      const band = plot.width / count;
      const every = named ? 1 : Math.max(1, Math.ceil(count / Math.max(2, Math.floor(plot.width / (Math.min(longest, 96) + 12)))));
      const x = paint(svg, plot, y);
      let taken = -Infinity, lastStart = Infinity;
      for (const at of [count - 1, ...Array(count - 1).keys()]) {
        const last = at === count - 1;
        if (labels[at] === undefined || (!last && (at % every !== 0 || count - 1 - at < every))) continue;
        const anchor = this.banded || (at > 0 && !last) ? 'middle' : last ? 'end' : 'start';
        const toEdge = this.banded ? 2 * Math.min(x(at), width - x(at)) : Infinity;
        const label = shorten(String(labels[at]), Math.min(named ? band - 6 : 96, toEdge)), wide = textWidth(label);
        const start = x(at) - (anchor === 'middle' ? wide / 2 : anchor === 'end' ? wide : 0);
        if (last) lastStart = start;
        else if (start < taken + 6 || start + wide > lastStart - 6) continue;
        else taken = start + wide;
        svg.append(h('text', { class: 'os-chart__axis', x: x(at), y: height - 2, 'text-anchor': anchor }, label));
      }
      const bubble = h('div', { class: 'os-tip', hidden: true });
      box.append(svg, bubble);
      const guide = h('line', { class: 'os-chart__guide', y1: plot.top, y2: plot.top + plot.height, visibility: 'hidden' });
      svg.append(guide);
      box.addEventListener('pointermove', (event) => {
        const along = (event.clientX - svg.getBoundingClientRect().left - plot.left) / plot.width;
        const picked = Math.min(count - 1, Math.max(0, this.banded ? Math.floor(along * count) : Math.round(along * (count - 1))));
        guide.setAttribute('x1', x(picked)); guide.setAttribute('x2', x(picked)); guide.setAttribute('visibility', this.banded ? 'hidden' : 'visible');
        bubble.replaceChildren(...tip(picked, text));
        bubble.hidden = false;
        const side = x(picked) > width / 2;
        bubble.style.left = side ? '' : `${x(picked) + 10}px`;
        bubble.style.maxWidth = `${Math.min(224, Math.max(x(picked), width - x(picked)) - 12)}px`;
        bubble.style.right = side ? `${width - x(picked) + 10}px` : '';
        svg.querySelectorAll('.os-chart__bar').forEach((bar) => bar.toggleAttribute('data-on', Number(bar.dataset.at) === picked));
      });
      box.addEventListener('pointerleave', () => { bubble.hidden = true; guide.setAttribute('visibility', 'hidden'); svg.querySelectorAll('[data-on]').forEach((bar) => bar.removeAttribute('data-on')); });
    }
  }

  // <os-line series='[{"name":"SteadyMen","values":[1,2,3]}]' labels='["1 nov","2 nov","3 nov"]' unit="$" area legend>
  define('os-line', { attributes: ['height', 'unit', 'area', 'legend', 'empty'], fields: ['series', 'labels'], resizes: true }, class extends Chart {
    draw() {
      const lines = (this.read('series', []) ?? []).filter((line) => Array.isArray(line?.values) && line.values.length);
      const labels = this.read('labels', []) ?? [];
      if (!lines.length) { this.empty('series'); return; }
      const count = Math.max(...lines.map((line) => line.values.length)), max = Math.max(...lines.flatMap((line) => line.values), 0);
      let place = () => 0;
      this.frame(count, max, labels, (svg, plot, y) => {
        place = (at) => plot.left + (count > 1 ? (at / (count - 1)) * plot.width : plot.width / 2);
        lines.forEach((line, index) => {
          const colour = line.color ?? series(index), points = line.values.map((value, at) => `${place(at)},${y(value ?? 0)}`);
          if (this.hasAttribute('area') && lines.length === 1) svg.append(h('path', { class: 'os-chart__area', fill: colour, d: `M${points.join('L')}L${place(line.values.length - 1)},${y(0)}L${place(0)},${y(0)}Z` }));
          svg.append(h('polyline', { class: 'os-chart__line', stroke: colour, points: points.join(' ') }), h('circle', { cx: place(line.values.length - 1), cy: y(line.values.at(-1) ?? 0), r: 3, fill: colour }));
        });
        return place;
      }, (at, text) => [
        labels[at] && h('div', { class: 'os-tip__head' }, labels[at]),
        ...lines.map((line, index) => h('div', { class: 'os-tip__line' }, h('span', { class: 'os-dot', style: `--dot:${line.color ?? series(index)}` }), h('span', {}, line.name ?? ''), h('span', {}, line.values[at] === undefined || line.values[at] === null ? '-' : text(line.values[at])))),
      ]);
      if (this.hasAttribute('legend') && lines.length > 1) this.append(h('os-legend', {}, lines.map((line, index) => h('span', {}, h('span', { class: 'os-dot', style: `--dot:${line.color ?? series(index)}` }), h('span', { title: line.name }, line.name ?? '')))));
    }
  });

  // <os-bars data='[{"label":"lun","value":12}]' unit="$">: one bar per entry; values='[…]' labels='[…]' also works
  define('os-bars', { attributes: ['height', 'unit', 'empty'], fields: ['data', 'values', 'labels'], resizes: true }, class extends Chart {
    banded = true;
    draw() {
      const values = this.read('values', null), names = this.read('labels', []);
      const bars = this.read('data', null) ?? (values ?? []).map((value, at) => ({ value, label: names[at] ?? '' }));
      if (!bars.length) { this.empty('data', 'values'); return; }
      const max = Math.max(...bars.map((bar) => bar.value ?? 0), 0);
      let place = () => 0;
      this.frame(bars.length, max, bars.map((bar) => bar.label ?? ''), (svg, plot, y) => {
        const band = plot.width / bars.length, thick = Math.max(2, Math.min(28, band * 0.7));
        place = (at) => plot.left + band * (at + 0.5);
        bars.forEach((bar, at) => {
          const tall = Math.max(bar.value > 0 ? 1.5 : 0, y(0) - y(bar.value ?? 0)), round = Math.min(4, thick / 2, tall);
          const from = place(at) - thick / 2, to = from + thick, foot = y(0), head = foot - tall;
          svg.append(h('path', { class: 'os-chart__bar', 'data-at': at, fill: bar.color ?? series(0), d: `M${from},${foot}V${head + round}Q${from},${head} ${from + round},${head}H${to - round}Q${to},${head} ${to},${head + round}V${foot}Z` }));
        });
        return place;
      }, (at, text) => [h('div', { class: 'os-tip__line' }, h('span', {}, bars[at].label ?? ''), h('span', {}, text(bars[at].value ?? 0)))]);
    }
  });

  // <os-spark values='[3,4,6,5,9]'>: a small line beside a number
  define('os-spark', { attributes: ['width', 'height', 'tone'], fields: ['values'] }, class extends Part {
    draw() {
      const values = this.read('values', []) ?? [], width = Number(this.getAttribute('width')) || 64, height = Number(this.getAttribute('height')) || 18;
      if (values.length < 2) { this.fill(); return; }
      const low = Math.min(...values), span = Math.max(...values) - low || 1;
      const points = values.map((value, at) => `${(at / (values.length - 1)) * width},${height - 2 - ((value - low) / span) * (height - 4)}`);
      this.fill(h('svg', { width, height, viewBox: `0 0 ${width} ${height}`, 'data-tone': this.getAttribute('tone'), 'aria-hidden': 'true' }, h('polyline', { class: 'os-chart__line', stroke: 'var(--tone, var(--series-1))', points: points.join(' ') })));
    }
  });

  // <os-rows data='[{"label":"Ismaël","value":6.1,"text":"6,10 $"}]'>: ranked bars; max="…" for a fixed scale
  define('os-rows', { attributes: ['max', 'colors', 'empty'], fields: ['data'] }, class extends Part {
    draw() {
      const rows = this.read('data', []) ?? [], max = Number(this.getAttribute('max')) || Math.max(...rows.map((row) => row.value ?? 0), 0) || 1;
      if (!rows.length && this.hasAttribute('empty')) { this.empty('data'); return; }
      this.fill(...rows.flatMap((row, index) => [
        h('span', { class: 'os-rows__label', title: row.label }, row.label ?? ''),
        h('span', { class: 'os-rows__track' }, h('span', { class: 'os-rows__fill', style: `display:block;width:${Math.min(100, (Math.max(0, row.value ?? 0) / max) * 100)}%;--dot:${row.color ?? (this.hasAttribute('colors') ? series(index) : series(0))}` })),
        h('span', { class: 'os-rows__value', title: row.text }, row.text ?? format.number(row.value ?? 0)),
      ]));
    }
  });

  // <os-meter label="Quota 5 h" value="62" max="100" text="62 %" tone="warn">
  define('os-meter', { attributes: ['label', 'value', 'max', 'text', 'tone'] }, class extends Part {
    draw() {
      const share = Math.min(1, Math.max(0, Number(this.getAttribute('value')) / (Number(this.getAttribute('max')) || 100)));
      this.dataset.tone = this.getAttribute('tone') ?? 'info';
      this.fill(
        h('div', { class: 'os-meter__head' }, h('span', { title: this.getAttribute('label') }, this.getAttribute('label') ?? ''), h('span', { title: this.getAttribute('text') }, this.getAttribute('text') ?? format.percent(share))),
        h('div', { class: 'os-meter__track', role: 'progressbar', 'aria-valuenow': Math.round(share * 100), 'aria-valuemin': 0, 'aria-valuemax': 100 }, h('div', { class: 'os-meter__fill', style: `width:${share * 100}%` })),
      );
    }
  });

  // <os-ring label="Objectif" value="41" max="60" text="41">: the same as a ring
  define('os-ring', { attributes: ['label', 'value', 'max', 'text', 'tone', 'size'] }, class extends Part {
    draw() {
      const share = Math.min(1, Math.max(0, Number(this.getAttribute('value')) / (Number(this.getAttribute('max')) || 100)));
      const size = Number(this.getAttribute('size')) || 72, thick = 5, radius = (size - thick) / 2, around = 2 * Math.PI * radius;
      const text = this.getAttribute('text') ?? format.percent(share), font = Math.min(15, (15 * (size - 2 * thick - 10)) / (textWidth(text) * 15 / 11 || 1));
      this.dataset.tone = this.getAttribute('tone') ?? 'info';
      this.fill(
        h('svg', { width: size, height: size, viewBox: `0 0 ${size} ${size}`, role: 'img', 'aria-label': `${this.getAttribute('label') ?? ''} ${format.percent(share)}` },
          h('circle', { class: 'os-ring__track', cx: size / 2, cy: size / 2, r: radius, 'stroke-width': thick }),
          share > 0 && h('circle', { class: 'os-ring__fill', cx: size / 2, cy: size / 2, r: radius, 'stroke-width': thick, 'stroke-dasharray': around, 'stroke-dashoffset': around * (1 - share), transform: `rotate(-90 ${size / 2} ${size / 2})` }),
          h('text', { class: 'os-ring__value', x: size / 2, y: size / 2 + font / 3, 'text-anchor': 'middle', style: `font-size:${font}px` }, text)),
        this.getAttribute('label') && h('span', { class: 'os-ring__label', title: this.getAttribute('label') }, this.getAttribute('label')),
      );
    }
  });

  // <os-list data='[{"title":"…","text":"…","value":"…","tone":"good","icon":"bell","avatar":"icons/app.png","href":"https://…"}]' wrap>
  define('os-list', { fields: ['data'], attributes: ['empty'] }, class extends Part {
    draw() {
      const items = this.read('data', []) ?? [];
      if (!items.length) { this.empty('data'); return; }
      this.fill(...items.map((item) => h(item.href ? 'a' : 'div', { class: 'os-item', href: item.href, target: item.href && '_blank', rel: item.href && 'noreferrer', 'data-tone': item.tone },
        item.icon ? h('os-tile', { icon: item.icon, color: item.color ?? item.tone, size: 28 }) : item.avatar !== undefined ? h('os-avatar', { name: item.title, src: item.avatar || null, size: 28 }) : item.tone && h('span', { class: 'os-item__mark' }),
        h('span', { class: 'os-item__text' }, h('span', { class: 'os-item__title', title: item.title }, item.title ?? ''), item.text && h('span', { class: 'os-item__sub', title: item.text }, item.text)),
        item.value !== undefined && item.value !== null && h('span', { class: 'os-item__value', title: item.value }, String(item.value)),
      )));
    }
  });

  // <os-table columns='[{"key":"app","label":"App","wide":true},{"key":"mrr","label":"MRR","align":"right"}]' rows='[{"app":"…","mrr":"…"}]'>
  define('os-table', { attributes: ['empty'], fields: ['columns', 'rows'] }, class extends Part {
    draw() {
      const columns = this.read('columns', []) ?? [], rows = this.read('rows', []) ?? [];
      if (!rows.length && this.hasAttribute('empty')) { this.empty('rows'); return; }
      this.fill(h('table', {},
        h('thead', {}, h('tr', {}, columns.map((column) => h('th', { 'data-align': column.align }, column.label ?? column.key)))),
        h('tbody', {}, rows.map((row) => h('tr', {}, columns.map((column) => h('td', { 'data-align': column.align, 'data-wide': column.wide, title: column.wide ? null : row[column.key] }, String(row[column.key] ?? '')))))),
      ));
    }
  });

  // <os-tabs options='["Jour","Semaine","Mois"]' value="Jour">: fires "change" with event.detail the option picked
  define('os-tabs', { attributes: ['value'], fields: ['options'] }, class extends Part {
    draw() {
      const options = this.read('options', []) ?? [], chosen = this.getAttribute('value') ?? options[0];
      this.fill(...options.map((option) => {
        const button = h('button', { type: 'button', 'aria-pressed': String(option === chosen), title: option }, option);
        button.addEventListener('click', () => { this.setAttribute('value', option); this.dispatchEvent(new CustomEvent('change', { detail: option, bubbles: true })); });
        return button;
      }));
    }
  });
  customElements.define('os-badge', class extends HTMLElement {
    static observedAttributes = ['tone'];
    connectedCallback() { if (this.hasAttribute('tone')) this.dataset.tone = this.getAttribute('tone'); }
    attributeChangedCallback() { if (this.hasAttribute('tone')) this.dataset.tone = this.getAttribute('tone'); else delete this.dataset.tone; }
  });
  customElements.define('os-legend', class extends HTMLElement {});

  // <os-updated at="2026-11-10T08:00:00Z" label="RevenueCat">: "RevenueCat · il y a 4 min", kept up to date
  define('os-updated', { attributes: ['at', 'label'] }, class extends Part {
    #tick = null;
    connectedCallback() { super.connectedCallback(); this.#tick = setInterval(() => this.redraw(), 30_000); }
    disconnectedCallback() { super.disconnectedCallback(); clearInterval(this.#tick); }
    draw() {
      const at = this.getAttribute('at'), when = at && !Number.isNaN(Number(at)) ? Number(at) : at;
      this.textContent = [this.getAttribute('label'), when ? format.ago(when) : null].filter(Boolean).join(' · ');
    }
  });

  // <os-empty title="Rien pour l'instant" text="…">, <os-error text="…">, <os-loading rows="3" block>
  const ICONS = {
    'os-empty': ['M22 12h-6l-2 3h-4l-2-3H2', 'M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z'],
    'os-error': ['m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3', 'M12 9v4', 'M12 17h.01'],
  };
  const notice = (tag) => define(tag, { attributes: ['title', 'text'] }, class extends Part {
    draw() {
      const title = this.getAttribute('title');
      this.fill(title && h('span', { class: 'os-empty__icon', 'aria-hidden': 'true' }, h('svg', { viewBox: '0 0 24 24' }, ICONS[tag].map((d) => h('path', { d })))), title && h('span', { class: 'os-empty__title' }, title), this.getAttribute('text') && h('span', {}, this.getAttribute('text')));
    }
  });
  notice('os-empty');
  notice('os-error');
  // <os-connect>: what to do before the mod's service answers, with the button that opens Snowkite's dialog; hidden
  // once connected. `refused`: the service no longer takes the key, set by the page when a call says so
  const SERVICES = { jira: 'Jira', linear: 'Linear', sentry: 'Sentry', github: 'GitHub', gitlab: 'GitLab' };
  const CONNECT_WORDS = {
    fr: { title: (service) => `Connecte ${service}`, connect: 'Quelques secondes, et tout s\'affiche ici.', refused: (service) => `${service} refuse la connexion: elle a expiré ou n'a pas les droits.`, computer: 'Ce mod se consulte depuis l\'ordinateur.', action: 'Connecter', again: 'Reconnecter' },
    en: { title: (service) => `Connect ${service}`, connect: 'A few seconds, and everything shows up here.', refused: (service) => `${service} refuses the connection: it has expired or lacks the rights.`, computer: 'This mod is read from the computer.', action: 'Connect', again: 'Reconnect' },
  };
  define('os-connect', { attributes: ['refused'] }, class extends Part {
    #connection = null;
    #stop = null;
    connectedCallback() {
      super.connectedCallback();
      this.#stop ??= watch('connection', (connection) => { this.#connection = connection; this.redraw(); });
    }
    disconnectedCallback() { super.disconnectedCallback(); this.#stop?.(); this.#stop = null; }
    draw() {
      const known = this.#connection, refused = this.hasAttribute('refused');
      this.hidden = !!known?.connected && !refused;
      if (!known) { this.fill(h('os-loading', { rows: 4 })); return; }
      const words = CONNECT_WORDS[language.startsWith('fr') ? 'fr' : 'en'], service = SERVICES[known.service] ?? '';
      const here = known.problem !== 'computer';
      const button = here && h('button', { class: 'os-button', type: 'button', 'data-variant': 'primary' }, icon('link'), refused ? words.again : words.action);
      if (button) button.addEventListener('click', connect);
      this.fill(h('span', { class: 'os-empty__icon', 'aria-hidden': 'true' }, icon('link')), h('span', { class: 'os-empty__title' }, words.title(service)), h('span', {}, refused ? words.refused(service) : words[known.problem] ?? words.connect), button);
    }
  });
  const bone = (kind, wide) => h('span', { class: 'os-skeleton', 'data-bone': kind, style: wide && `--wide: ${wide}` });
  const times = (count, make) => Array.from({ length: count }, (_, at) => make(at));
  const WIDTHS = ['90%', '65%', '80%', '55%'];
  const ghostCard = (at) => h('span', { class: 'os-ghost-card' }, h('span', { class: 'os-ghost-line' }, bone('square'), bone('text', '45%')), bone('text', WIDTHS[at % 4]), h('span', { class: 'os-ghost-line' }, bone('pill', '5rem'), bone('text', '2.5rem')));
  const GHOSTS = {
    board: (rows, columns) => times(columns, (column) => h('span', { class: 'os-ghost-column' }, h('span', { class: 'os-ghost-line' }, bone('dot'), bone('text', '5rem')), ...times(Math.max(1, rows - (column % 2)), (at) => ghostCard(at + column)))),
    cards: (rows) => times(rows, ghostCard),
    list: (rows) => times(rows, (at) => h('span', { class: 'os-ghost-line' }, bone('tile'), h('span', { class: 'os-ghost-text' }, bone('text', WIDTHS[at % 4]), bone('text', '35%')), bone('text', '2.5rem'))),
    detail: (rows) => [bone('text', '40%'), bone('title', '80%'), bone('pill', '9rem'), ...times(rows, (at) => h('span', { class: 'os-ghost-line' }, bone('text', '4.5rem'), bone('text', ['3.5rem', '6rem', '4.5rem'][at % 3])))],
    stats: (rows) => times(rows, () => h('span', { class: 'os-ghost-card' }, bone('text', '45%'), bone('title', '65%'))),
  };
  define('os-loading', { attributes: ['rows', 'block', 'shape', 'columns'] }, class extends Part {
    draw() {
      this.setAttribute('aria-busy', 'true');
      const shape = this.getAttribute('shape');
      if (Object.hasOwn(GHOSTS, shape ?? '')) {
        const columns = Number(this.getAttribute('columns')) || 3;
        this.style.setProperty('--columns', columns);
        this.fill(...GHOSTS[shape](Number(this.getAttribute('rows')) || 3, columns));
        return;
      }
      this.fill(this.hasAttribute('block') && h('div', { class: 'os-skeleton', 'data-block': true }), ...Array.from({ length: Number(this.getAttribute('rows')) || 3 }, () => h('div', { class: 'os-skeleton' })));
    }
  });

  // <os-icon name="play">
  define('os-icon', { attributes: ['name'] }, class extends Part { draw() { this.fill(icon(this.getAttribute('name'))); } });

  // <os-tile icon="code-xml" color="1" size="32" state="now">: an icon in its coloured square; state: done, now or next
  define('os-tile', { attributes: ['icon', 'color', 'size'] }, class extends Part {
    draw() {
      this.style.setProperty('--paint', colour(this.getAttribute('color')) ?? 'var(--color-text-secondary)');
      this.style.setProperty('--tile', `${Number(this.getAttribute('size')) || 32}px`);
      this.fill(icon(this.getAttribute('icon')));
    }
  });

  // <os-avatar name="SteadyMen" src="icons/steadymen.png" size="32">: a picture, else the name's initial on its own colour
  define('os-avatar', { attributes: ['name', 'src', 'size'] }, class extends Part {
    draw() {
      const name = this.getAttribute('name') ?? '', src = this.getAttribute('src');
      this.style.setProperty('--tile', `${Number(this.getAttribute('size')) || 32}px`);
      this.style.setProperty('--paint', colourOf(name));
      const initial = h('span', { 'aria-hidden': 'true' }, [...name.replace(/^[^\p{L}\p{N}]+/u, '')][0]?.toUpperCase() ?? '?');
      if (!src) { this.fill(initial); return; }
      const picture = h('img', { src, alt: '' });
      picture.addEventListener('error', () => this.fill(initial));
      this.fill(picture);
    }
  });

  // <os-tag color="5" icon="git-pull-request">CI verte</os-tag>: a word on its own colour (a tone, 1 to 8, or a CSS colour)
  define('os-tag', { attributes: ['color', 'icon'] }, class extends Part {
    draw() {
      const paint = colour(this.getAttribute('color'));
      if (paint) this.style.setProperty('--paint', paint); else this.style.removeProperty('--paint');
      this.querySelector(':scope > svg')?.remove();
      if (this.getAttribute('icon')) this.prepend(icon(this.getAttribute('icon')));
    }
  });

  // <os-state progress="0.4" tone="warn">: how far a thing is, as a small disc: 0 dashed, 1 ticked
  define('os-state', { attributes: ['progress', 'tone'] }, class extends Part {
    draw() {
      const share = Math.min(1, Math.max(0, Number(this.getAttribute('progress')) || 0));
      this.dataset.tone = this.getAttribute('tone') ?? 'idle';
      this.fill(h('svg', { viewBox: '0 0 14 14', 'aria-hidden': 'true' }, share === 1
        ? [h('circle', { cx: 7, cy: 7, r: 6.5, fill: 'currentColor' }), h('path', { class: 'os-state__tick', d: 'm4.4 7.2 1.8 1.8 3.5-3.7' })]
        : [h('circle', { class: 'os-state__edge', cx: 7, cy: 7, r: 6, 'stroke-dasharray': share ? null : '2.2 1.57' }), share > 0 && h('circle', { class: 'os-state__part', cx: 7, cy: 7, r: 1.75, 'stroke-dasharray': `${share * 11} 11`, transform: 'rotate(-90 7 7)' })]));
    }
  });

  // <os-head tone="good" title="Tout roule" text="10 apps sur 10"> actions </os-head>: what to know first, its actions at the right
  define('os-head', { attributes: ['title', 'text', 'tone'] }, class extends Part {
    draw() {
      this.dataset.tone = this.getAttribute('tone') ?? 'idle';
      this.querySelector(':scope > .os-head__text')?.remove();
      this.prepend(h('div', { class: 'os-head__text' }, h('span', { class: 'os-head__title' }, this.getAttribute('title') ?? ''), this.getAttribute('text') && h('span', { class: 'os-head__sub' }, this.getAttribute('text'))));
    }
  });

  // <os-steps data='[{"title":"Dev","text":"Code le ticket","icon":"code-xml","color":"1","state":"done","value":"24 min"}]' compact>
  define('os-steps', { attributes: ['compact'], fields: ['data'] }, class extends Part {
    draw() {
      const steps = this.read('data', []) ?? [], compact = this.hasAttribute('compact');
      const tile = (step, size) => h('os-tile', { icon: step.icon ?? 'circle-dashed', color: step.color, size, state: step.state, title: compact ? step.title : null });
      if (compact) { this.fill(...steps.map((step) => tile(step, 22))); return; }
      this.fill(...steps.map((step) => h('div', { class: 'os-step', 'data-state': step.state },
        tile(step, 32),
        h('span', { class: 'os-step__text' }, h('span', { class: 'os-step__title', title: step.title }, step.title ?? ''), step.text && h('span', { class: 'os-step__sub', title: step.text }, step.text)),
        (step.value || step.state === 'done') && h('span', { class: 'os-step__value' }, step.value, step.state === 'done' && icon('circle-check')))));
    }
  });

  // <os-facts data='[{"label":"Priorité","value":"Haute","icon":"chevrons-up","tone":"bad"}]'>: a name, its value at the right
  define('os-facts', { fields: ['data'] }, class extends Part {
    draw() {
      this.fill(...(this.read('data', []) ?? []).map((fact) => h('div', { class: 'os-fact' },
        h('span', { class: 'os-fact__label' }, fact.label ?? ''),
        h('span', { class: 'os-fact__value', 'data-tone': fact.tone, title: typeof fact.value === 'string' ? fact.value : null }, fact.icon && icon(fact.icon), fact.value instanceof Node ? fact.value : h('span', {}, String(fact.value ?? '-'))))));
    }
  });

  // <os-history data='[{"tone":"good","title":"lundi"}]' slots="14" size="small">: one block per run or per day, the last at the right
  define('os-history', { attributes: ['slots', 'size'], fields: ['data'] }, class extends Part {
    draw() {
      const given = this.read('data', []) ?? [], slots = Number(this.getAttribute('slots')) || given.length;
      const shown = given.slice(-slots);
      this.fill(...Array.from({ length: slots - shown.length }, () => h('span', {})), ...shown.map((run) => h('span', { 'data-tone': run.tone, title: run.title })));
    }
  });

  // <os-card selected href="…"> <header> <h3> <p> <footer> </os-card>: one thing among others; `action` makes it fire "open"
  define('os-card', { attributes: ['href', 'action'] }, class extends Part {
    #live = false;
    draw() {
      if (this.#live || !(this.hasAttribute('href') || this.hasAttribute('action'))) return;
      this.#live = true;
      this.tabIndex = 0;
      this.setAttribute('role', this.hasAttribute('href') ? 'link' : 'button');
      const act = (event) => {
        if (event.target.closest('button, a, input, textarea, select, summary')) return;
        if (this.hasAttribute('href')) window.open(this.getAttribute('href'), '_blank', 'noopener');
        else this.dispatchEvent(new CustomEvent('open', { bubbles: true }));
      };
      this.addEventListener('click', act);
      this.addEventListener('keydown', (event) => { if (event.target === this && (event.key === 'Enter' || event.key === ' ')) { event.preventDefault(); act(event); } });
    }
  });
  customElements.define('os-cards', class extends HTMLElement {});
  customElements.define('os-grid', class extends HTMLElement {});

  // <os-column title="En cours" tone="warn" progress="0.4"> cards </os-column>, in an <os-board>
  define('os-column', { attributes: ['title', 'tone', 'progress', 'count', 'empty'] }, class extends Part {
    get size() { return Number(this.getAttribute('count') ?? this.querySelectorAll(':scope > os-card').length); }
    draw() {
      for (const own of this.querySelectorAll(':scope > :is(.os-column__head, .os-column__none)')) own.remove();
      if (!this.querySelector(':scope > os-card')) this.append(h('span', { class: 'os-column__none' }, this.getAttribute('empty') ?? nothing()));
      this.prepend(h('div', { class: 'os-column__head' }, h('os-state', { progress: this.getAttribute('progress') ?? 0, tone: this.getAttribute('tone') }), h('span', { title: this.getAttribute('title') }, this.getAttribute('title') ?? ''), h('span', { class: 'os-column__count' }, String(this.size))));
      this.closest('os-board')?.redraw?.();
    }
  });
  // <os-board value="En cours"> columns </os-board>: side by side, or one at a time under tabs when they would get too thin
  const THIN_COLUMN = 144, COLUMN_GAP = 12;
  define('os-board', { attributes: ['value'], resizes: true }, class extends Part {
    draw() {
      const columns = [...this.querySelectorAll(':scope > os-column')];
      const full = columns.filter((column) => column.size).length || 1, bare = columns.length - full;
      this.toggleAttribute('narrow', (this.clientWidth - 2 * COLUMN_GAP - (columns.length - 1) * COLUMN_GAP - bare * 104) / full < THIN_COLUMN);
      const label = (column) => `${column.getAttribute('title')} ${column.size ?? 0}`;
      const chosen = columns.find((column) => column.getAttribute('title') === this.getAttribute('value')) ?? columns.find((column) => column.size) ?? columns[0];
      for (const column of columns) column.toggleAttribute('data-on', column === chosen);
      this.style.setProperty('--columns', columns.map((column) => (column.size ? 'minmax(0, 1fr)' : 'minmax(6.5rem, 0.5fr)')).join(' '));
      let tabs = this.querySelector(':scope > os-tabs');
      if (!tabs) {
        tabs = h('os-tabs');
        tabs.addEventListener('change', (event) => {
          event.stopPropagation();
          const picked = [...this.querySelectorAll(':scope > os-column')].find((column) => label(column) === event.detail);
          if (picked) this.setAttribute('value', picked.getAttribute('title'));
        });
        this.prepend(tabs);
      }
      tabs.options = columns.map(label);
      if (chosen) tabs.setAttribute('value', label(chosen));
    }
  });

  // <os-split open> <div> the list </div> <os-detail> one of it </os-detail> </os-split>: side by side, or the detail in the
  // place of the list when the mod is narrow, with a way back (the "close" event)
  define('os-split', { attributes: ['back'] }, class extends Part {
    draw() {
      const detail = this.querySelector(':scope > os-detail');
      if (!detail || detail.querySelector(':scope > .os-split__back')) return;
      const back = h('button', { class: 'os-button os-split__back', type: 'button', 'data-variant': 'quiet', 'data-size': 'small' }, icon('chevron-left'), this.getAttribute('back') ?? (language.startsWith('fr') ? 'Retour' : 'Back'));
      back.addEventListener('click', () => { this.removeAttribute('open'); this.dispatchEvent(new CustomEvent('close', { bubbles: true })); });
      detail.prepend(back);
    }
  });
  customElements.define('os-detail', class extends HTMLElement {
    // written in the page, it is there after its os-split drew: the way back is added now
    connectedCallback() { this.closest('os-split')?.redraw?.(); }
    /** Its content replaced by these, the way back kept. */
    show(...children) {
      this.replaceChildren(...[this.querySelector(':scope > .os-split__back'), ...children].filter(Boolean));
      this.scrollTop = 0;
      this.closest('os-split')?.redraw?.();
    }
  });

  // <os-clamp lines="5"><p>a long text</p></os-clamp>: cut after `lines`, with a button for the rest when there is some ("toggle" event)
  define('os-clamp', { attributes: ['lines', 'open'], resizes: true }, class extends Part {
    draw() {
      const text = this.firstElementChild;
      if (!text) return;
      this.style.setProperty('--lines', this.getAttribute('lines') ?? 5);
      const open = this.hasAttribute('open'), french = language.startsWith('fr');
      let more = this.querySelector(':scope > .os-button');
      if (!more) {
        more = h('button', { class: 'os-button', type: 'button', 'data-variant': 'quiet', 'data-size': 'small' });
        more.addEventListener('click', () => { this.toggleAttribute('open'); this.dispatchEvent(new CustomEvent('toggle', { detail: this.hasAttribute('open') })); });
        this.append(more);
      }
      more.hidden = !open && text.scrollHeight <= text.clientHeight + 1;
      more.textContent = open ? (french ? 'Voir moins' : 'Show less') : french ? 'Voir plus' : 'Show more';
      more.setAttribute('aria-expanded', String(open));
    }
  });

  const TOASTS = 4, TOAST_MS = { bad: 8000, other: 4500 };
  let toasts = null;
  /**
   * Says `text` at the top of the mod for a moment, as Snowkite does: `tone` 'good', 'bad', 'warn' or 'info', and `action`
   * ({ label, run }) for a button. A click puts it away, and it waits while the pointer is on it. Returns what puts it away.
   */
  function toast(text, { tone = null, action = null } = {}) {
    if (!toasts) { toasts = h('div', { class: 'os-toasts', role: 'status', 'aria-live': 'polite' }); root.append(toasts); }
    const said = String(text);
    for (const each of [...toasts.children]) if (each.firstChild.textContent === said) each.remove();
    let timer = null;
    const line = h('div', { class: 'os-toast', 'data-tone': tone });
    const dismiss = () => { clearTimeout(timer); line.remove(); };
    const wait = () => { clearTimeout(timer); timer = setTimeout(dismiss, TOAST_MS[tone] ?? TOAST_MS.other); };
    const words = h('button', { class: 'os-toast__text', type: 'button' }, said);
    words.addEventListener('click', dismiss);
    line.append(words);
    if (action) {
      const button = h('button', { class: 'os-button', type: 'button', 'data-size': 'small' }, action.label);
      button.addEventListener('click', () => { dismiss(); action.run(); });
      line.append(button);
    }
    line.addEventListener('pointerenter', () => clearTimeout(timer));
    line.addEventListener('pointerleave', wait);
    toasts.append(line);
    while (toasts.children.length > TOASTS) toasts.firstChild.remove();
    wait();
    return dismiss;
  }

  window.OpenSpace = { ready, watch, data, env, onRefresh, toast, runTrigger, launchPipeline, draftSession, openSession, connect, call, files, store, last, json, format, h, icon, get language() { return language; } };
  const contentHeight = () => {
    const body = document.body;
    // what the content covers, nested parts included (a wrapper in display: contents has no box of its own)
    const range = document.createRange();
    range.selectNodeContents(body);
    return Math.ceil(range.getBoundingClientRect().bottom + window.scrollY + parseFloat(getComputedStyle(body).paddingBottom));
  };
  // the height its content needs, charts at their base height, for its window to fit it (until the user gives the
  // window a size of their own); then the charts without a height of their own share what the card has left
  let told = 0;
  const measure = () => {
    if (!document.body) return;
    root.toggleAttribute('data-measuring', true);
    const height = contentHeight();
    root.toggleAttribute('data-measuring', false);
    if (height > 0 && Math.abs(height - told) > 1) { told = height; say({ kind: 'size', height }); }
    if (document.querySelector('.os-chart:not([data-fixed])')) shareFreeHeight(height);
  };
  function shareFreeHeight(height) {
    const free = window.innerHeight - height;
    const fits = (extra) => {
      root.style.setProperty('--chart-extra', `${extra}px`);
      return contentHeight() - height <= free;
    };
    if (free < 12) { fits(0); return; }
    if (fits(free)) return;
    let most = 0, over = free;
    while (over - most > 1) {
      const middle = Math.floor((most + over) / 2);
      if (fits(middle)) most = middle; else over = middle;
    }
    fits(most);
  }
  const redrawCharts = () => { for (const chart of document.querySelectorAll('os-line, os-bars')) chart.redraw(); };
  addEventListener('os:theme', redrawCharts);
  addEventListener('resize', () => requestAnimationFrame(measure));
  document.fonts.addEventListener('loadingdone', redrawCharts);
  const sizing = new ResizeObserver(() => requestAnimationFrame(measure));
  const observeAll = () => { if (!document.body) return; sizing.observe(document.body); for (const child of document.body.children) sizing.observe(child); };
  new MutationObserver(observeAll).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['hidden'] });
  addEventListener('DOMContentLoaded', () => { observeAll(); measure(); });
  // Escape pressed in the mod reaches Snowkite's page, as in any page it frames
  addEventListener('keydown', (event) => { if (event.key === 'Escape') say({ kind: 'escape' }); });
  say({ kind: 'ready' });
})();
