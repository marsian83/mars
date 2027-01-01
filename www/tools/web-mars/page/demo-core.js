(() => {
  const now = () => Math.floor(Date.now() / 1000);
  const clone = (value) => (value === undefined ? undefined : JSON.parse(JSON.stringify(value)));
  const isObject = (value) => value && typeof value === 'object' && !Array.isArray(value);

  function merge(target, patch) {
    if (!isObject(patch)) return patch;
    const out = isObject(target) ? { ...target } : {};
    for (const [k, v] of Object.entries(patch)) {
      if (v === null) delete out[k];
      else out[k] = merge(out[k], v);
    }
    return out;
  }

  function hash(text) {
    let h = 2166136261;
    for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
    return (h >>> 0).toString(16);
  }

  const APPS = [
    { id: 'app:settings', title: 'Settings', glyph: '󰒓', words: 'settings preferences theme wallpaper colours control', open: ['settings', ''] },
    { id: 'app:store', title: 'Store', glyph: '󰏓', words: 'store apps install software packages', open: ['store', ''] },
    { id: 'app:terminal', title: 'Terminal', glyph: '', words: 'terminal shell console zsh command line', open: ['terminal', ''] },
    { id: 'app:files', title: 'Files', glyph: '󰉋', words: 'files folder explorer documents downloads pictures', open: ['files', ''] },
  ];

  const VOLUME = ['\u{F057F}', '\u{F0580}', '\u{F057E}'];
  const VOLUME_OFF = '\u{F075F}';
  const MIC = '\u{F036C}';
  const MIC_OFF = '\u{F036D}';
  const BAR_VOLUME = ['\u{F026}', '\u{F027}', '\u{F028}'];
  const BAR_MUTED = '\u{EEE8}';
  const DEVICE_GLYPHS = { headphones: '\u{F02CB}', headset: '\u{F02CE}', hdmi: '\u{F0379}', bluetooth: '\u{F00B0}', usb: '\u{F0553}', mic: MIC };
  const SPEAKER = '\u{F04C3}';
  const EARTH = '\u{F01E7}';

  const VPN_COUNTRIES = [
    ['nl', 'Netherlands', [['ams', 'Amsterdam']]], ['de', 'Germany', [['fra', 'Frankfurt'], ['ber', 'Berlin'], ['dus', 'Düsseldorf']]],
    ['se', 'Sweden', [['sto', 'Stockholm'], ['got', 'Gothenburg'], ['mma', 'Malmö']]], ['ch', 'Switzerland', [['zrh', 'Zurich']]],
    ['gb', 'United Kingdom', [['lon', 'London'], ['man', 'Manchester']]], ['us', 'USA', [['nyc', 'New York'], ['lax', 'Los Angeles'], ['chi', 'Chicago'], ['sea', 'Seattle']]],
    ['ca', 'Canada', [['tor', 'Toronto'], ['van', 'Vancouver']]], ['jp', 'Japan', [['tyo', 'Tokyo'], ['osa', 'Osaka']]],
    ['sg', 'Singapore', [['sin', 'Singapore']]], ['au', 'Australia', [['syd', 'Sydney'], ['mel', 'Melbourne']]],
    ['fr', 'France', [['par', 'Paris'], ['mrs', 'Marseille']]], ['es', 'Spain', [['mad', 'Madrid'], ['bcn', 'Barcelona']]],
    ['it', 'Italy', [['mil', 'Milan']]], ['no', 'Norway', [['osl', 'Oslo']]], ['fi', 'Finland', [['hel', 'Helsinki']]],
    ['br', 'Brazil', [['sao', 'São Paulo']]], ['in', 'India', [['bom', 'Mumbai']]], ['za', 'South Africa', [['jnb', 'Johannesburg']]],
  ];

  function calc(text) {
    const expr = text.replace(/^=/, '').replace(/×/g, '*').replace(/÷/g, '/').replace(/\^/g, '**');
    if (!/\d/.test(expr) || !/^[\d\s+\-*/().%*]+$/.test(expr) || !/[+\-*/%]/.test(expr)) return null;
    try {
      const value = Function(`"use strict"; return (${expr});`)();
      if (typeof value !== 'number' || !Number.isFinite(value)) return null;
      return String(Math.round(value * 1e10) / 1e10);
    } catch {
      return null;
    }
  }

  function words(text) {
    return text.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  }

  function matches(query, hay) {
    const have = words(hay);
    return words(query).every((w) => have.some((h) => h.startsWith(w)));
  }

  function terminalCommand(name, summary, usages, runs = '') {
    return {
      name, summary, runs, search: '',
      usages: usages.map(([usage, description]) => ({ usage, description, pieces: [{ text: usage, blank: false }] })),
      sample: { command: usages[0][0], prints: [], ends_in: '' },
    };
  }
  function gpuName(raw) {
    let name = raw;
    const angle = /^ANGLE \((.*)\)$/.exec(name);
    if (angle) {
      const parts = [];
      let depth = 0, from = 0;
      const inner = angle[1];
      for (let i = 0; i < inner.length; i++) {
        if (inner[i] === '(') depth++;
        else if (inner[i] === ')') depth--;
        else if (inner[i] === ',' && depth === 0) { parts.push(inner.slice(from, i).trim()); from = i + 1; }
      }
      parts.push(inner.slice(from).trim());
      name = parts[1] ?? parts[0];
    }
    const wrapped = /^(?:Vulkan|OpenGL(?: ES)?|Direct3D\S*)\s+[\d.]+\s+\((.*)\)$/.exec(name);
    if (wrapped) name = wrapped[1];
    name = name.replace(/^ANGLE Metal Renderer:\s*/, '').replace(/^Mesa\s+/, '').replace(/\s*\(0x[0-9a-f]+\)/gi, '')
      .replace(/\((?:R|TM)\)/g, '').replace(/\s+Direct3D.*$/, '').replace(/\/PCIe.*$/, '').replace(/\s*,?\s*OpenGL.*$/, '')
      .replace(/\s+/g, ' ').trim();
    return name || 'WebGL 2';
  }

  function createDemoCore(data, hooks) {
    const topics = new Map();
    const pageNames = new Map();
    for (const { page, title } of data.settingsIndex ?? []) if (!pageNames.has(page)) pageNames.set(page, title);
    const subscribed = new Set();
    for (const name of ['handlers.defaults', 'gamemode.games'])
      if (!(data.welcome.topics ?? []).some((t) => t.name === name)) (data.welcome.topics ??= []).push({ name, kind: 'state' });
    if (!data.welcome.topics.some((t) => t.name === 'hypr.rise')) data.welcome.topics.push({ name: 'hypr.rise', kind: 'stream' });
    const files = globalThis.createDemoFiles({ subscribed, topic, publish, emit, open: openApp,
      place: (source, path) => (source ? hooks.download?.(`fs${source}`, path) : null) });
    for (const entry of files.catalog)
      if (!data.welcome.topics.some((t) => t.name === entry.name)) data.welcome.topics.push(entry);
    const kinds = new Map((data.welcome.topics ?? []).map((t) => [t.name, t.kind]));
    const live = globalThis.createDemoLive({ publish });
    let send = () => {};
    let launcherRev = 1;
    let notifyId = 0;
    let activeWs = 1;
    const wsWindows = new Map();
    const WORKSPACES = 5;
    let monitorId = '';
    let store = null;
    let storeLoading = null;
    let walls = { catalogs: {}, thumbs: {}, pointers: {} };
    const wallsLoading = hooks.fetchJson('demo-walls.json').then((w) => { walls = w; }).catch(() => {});

    for (const [name, t] of Object.entries(data.topics)) topics.set(name, { data: t.data, ready: t.ready !== false, seq: 1 });

    const ROLE_APPS = {
      browser: [['app.zen_browser.zen', 'Zen', '9714ef9ee8aeb15c32daa2306e2d63dc'], ['org.mozilla.firefox', 'Firefox', '3a70a2f07946c206b8cc2ad4adfc1ee1'], ['com.brave.Browser', 'Brave', '3633fac6cd327d8e6fd44eda627dc225']],
      mail: [['org.mozilla.thunderbird', 'Thunderbird', 'bd7c5eb04257fccdc3d30b80cb94a8cd'], ['org.gnome.Geary', 'Geary', 'aa74f430fc5f65578865cf9bf0fc0d8b']],
      files: [['org.gnome.Nautilus', 'Files', '59a376fcae5472b67bf7f9feff9154f4']],
      terminal: [['com.mitchellh.ghostty.desktop', 'Ghostty', 'cfe91f7abf4a4f7c3aad7865073640d8'], ['kitty', 'kitty', '0b091f9d457e1d1591e526b5d5afef97'], ['org.wezfurlong.wezterm', 'WezTerm', '2f584e812c7e529d760021b67a93af7e']],
      text: [['dev.zed.Zed', 'Zed', '2eddf49a3272da76b80d33d361ddd55e'], ['org.gnome.TextEditor', 'Text Editor', '7889d06f7c6b1e86d8c4dec70e788f4b'], ['com.visualstudio.code', 'Visual Studio Code', '687b82c02441503307a40439b204dae0']],
      images: [['org.gnome.Loupe', 'Image Viewer', '6fb65b426108a366095fec0e2bdf2de9'], ['org.gnome.Shotwell', 'Shotwell', 'f797047d17736a2801a3fe7fabddf961']],
      video: [['io.mpv.Mpv', 'mpv', '72a6e6bbe1dd9e4fe9d9baf4a42a8250'], ['org.videolan.VLC', 'VLC', '4302661e2c753d6be5a1c6931b985669'], ['io.github.celluloid_player.Celluloid', 'Celluloid', '23f8f986e4c643b295770c3843fd4f76']],
      music: [['io.bassi.Amberol', 'Amberol', '30774ce3c51261ed38f721e9e6a7e1dc'], ['org.gnome.Rhythmbox3', 'Rhythmbox', '428262b3a2c19e4af5f7e34f36da6c98']],
      pdf: [['org.gnome.Papers', 'Document Viewer', 'e502b4cda95e7ea266b5c50d0e1e730e'], ['org.kde.okular', 'Okular', 'ea2e9cdd5f57be2eb0ba6d3adcba1fa6']],
    };
    const roleChoices = (role) => ROLE_APPS[role].map(([id, name, icon]) => ({ id, name, icon: `/demo/store/icons/${icon}.png` }));
    topics.set('handlers.defaults', { seq: 1, ready: true, data: { roles: Object.keys(ROLE_APPS).map((role) => ({ role, app: roleChoices(role)[0], choices: roleChoices(role), elsewhere: [] })) } });

    const TERMINAL = { shell: 'zsh', text_size: 'default', cursor: 'block', cursor_blink: false, suggest: true, colour: true,
      copy_on_select: false, right_click: 'menu', notify: true, notify_after: 10, ask_before_closing: false };
    topics.set('terminal', { seq: 1, ready: true, data: { ...TERMINAL, ...topics.get('terminal')?.data } });
    topics.set('terminal.lines', { seq: 1, ready: true, data: { theme: null, terminal: null, bash: null, zsh: null } });
    topics.set('terminal.prompts', { seq: 1, ready: true, data: { shell: 'zsh', listed: true, own: null, ...topics.get('terminal.prompts')?.data } });

    const PICTURE = { upscale: 'off', latest_dlss: false, frame_limit: 0, overlay: 'off', graphics_chip: 'dedicated' };
    const GAMES = [['80', 'Harbour', false], ['70', 'Paper Boats', true], ['60', 'Moon Orchard', false]];
    topics.set('gamemode', { seq: 1, ready: true, data: { ...topics.get('gamemode')?.data, steam_installed: true, upscaler_installed: true, overlay_installed: true } });
    topics.set('gamemode.games', { seq: 1, ready: true, data: {
      every: PICTURE, frame_limits: [30, 60], chips: [], latest_dlss: false, overlay_app: 'pkg:mangohud', steam_ready: true,
      tools: [{ key: 'ge_proton', name: 'GE-Proton', upscales: true }], default_tool: 'ge_proton', changing: null, playing: null,
      games: GAMES.map(([id, name, linux]) => ({ id, name, last_played: null, cover: null, linux_build: linux, set_up: true, pinned: null, own: null })),
    } });

    const AS_USUAL = { level: 'show', until: null, sound: true, stays: false, in_quiet: false };
    const WEEK = [['org.telegram.desktop', 'Telegram', 41], ['zen.desktop', 'Zen Browser', 23], ['com.marslinux.inbox.desktop', 'Inbox', 12]];
    topics.set('notify', { seq: 1, ready: true, data: { ...topics.get('notify')?.data, while_sharing: true, night: { on: false, days: ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'], from: '22:00', to: '07:00' }, quiet: null, missed: null } });
    topics.set('notify.apps', { seq: 1, ready: true, data: WEEK.map(([id, name, count]) => ({ id, name, icon: id.replace('.desktop', ''), count, ...AS_USUAL })) });

    function kindOf(name) {
      const family = name.split('/')[0];
      return kinds.get(name) ?? kinds.get(family + '/*') ?? kinds.get(family) ?? 'state';
    }

    function familyDefault(name) {
      const family = name.split('/')[0];
      const arg = name.slice(family.length + 1);
      if (family === 'hypr.bar') return { data: barSlots(), ready: true };
      if (family === 'calendar.events') return { data: live.events(arg), ready: true };
      if (family === 'store.category') return { data: store?.lists[arg] ?? [], ready: !!store };
      if (family === 'store.app') return { data: storePage(arg), ready: !!store };
      for (const [known, t] of topics) if (known.split('/')[0] === family && known.includes('/')) return { data: t.data, ready: t.ready };
      const kind = kindOf(name);
      return { data: kind === 'list' ? [] : kind === 'stream' ? null : {}, ready: kind !== 'state' };
    }

    function topic(name) {
      if (!topics.has(name)) topics.set(name, { seq: 1, ...familyDefault(name) });
      return topics.get(name);
    }

    function emit(message) {
      send(JSON.stringify(message));
    }

    function filesIn(value, out = new Set()) {
      if (typeof value === 'string') {
        const m = /^(?:file:\/\/)?(\/demo\/[^?#]+\.(?:png|jpe?g|svg|webp))$/.exec(value);
        if (m) out.add(m[1]);
      } else if (Array.isArray(value)) {
        for (const v of value) filesIn(v, out);
      } else if (isObject(value)) {
        for (const v of Object.values(value)) filesIn(v, out);
      }
      return out;
    }

    function hydrated(value) {
      const files = [...filesIn(value)].filter((f) => !hooks.has(f));
      if (!files.length) return null;
      return Promise.all(files.map((f) => hooks.ensureFile(f).catch(() => {})));
    }

    function snap(name) {
      const t = topic(name);
      const seq = t.seq;
      const out = () => {
        if (topic(name).seq !== seq || !subscribed.has(name)) return;
        if (kindOf(name) === 'stream') emit({ t: 'val', topic: name, data: t.data });
        else emit({ t: 'snap', topic: name, seq: t.seq, ready: t.ready, data: t.data });
      };
      const waiting = hydrated(t.data);
      if (waiting) waiting.then(out);
      else out();
    }

    function publish(name, value, patch = false) {
      const t = topic(name);
      t.data = patch ? merge(t.data, value) : value;
      t.ready = true;
      t.seq += 1;
      if (subscribed.has(name)) snap(name);
    }

    function update(name, change) {
      publish(name, change(clone(topic(name).data)));
    }

    function updateGame(id, change) {
      update('gamemode.games', (page) => ({ ...page, games: page.games.map((game) => (game.id === id ? { ...game, ...change(game) } : game)) }));
    }

    function setGames({ game, ...args }) {
      const picture = Object.fromEntries(Object.entries(args).filter(([key]) => key in PICTURE));
      const choices = Object.fromEntries(Object.entries(args).filter(([key]) => !(key in PICTURE)));
      update('gamemode', (all) => ({ ...all, choices: { ...all.choices, ...choices } }));
      if (game) updateGame(game, ({ own }) => ({ own: { ...own, ...picture } }));
      else update('gamemode.games', (page) => ({ ...page, every: { ...page.every, ...picture } }));
      return {};
    }

    function changeSteam({ run_with: run, then }) {
      if (run?.game) updateGame(run.game, () => ({ pinned: run.tool ?? null }));
      else if (run) update('gamemode.games', (page) => ({ ...page, default_tool: run.tool ?? null }));
      return then ? setGames(then) : {};
    }

    function publishFamily(prefix, make) {
      for (const name of subscribed) if (name.startsWith(prefix)) publish(name, make(name));
    }

    const inSeconds = (seconds) => (seconds ? Math.floor(Date.now() / 1000) + seconds : null);
    function nextMorning() {
      const morning = new Date();
      if (morning.getHours() >= 8) morning.setDate(morning.getDate() + 1);
      return Math.floor(morning.setHours(8, 0, 0, 0) / 1000);
    }

    function countNote(key, name) {
      const apps = topic('notify.apps').data;
      const known = apps.find((app) => app.id === key) ?? { id: key, name, icon: '', count: 0, ...AS_USUAL };
      const counted = { ...known, count: known.count + 1 };
      publish('notify.apps', [counted, ...apps.filter((app) => app.id !== key)].sort((a, b) => b.count - a.count));
      return known;
    }

    function chooseForApp({ key, for_s: seconds, ...change }) {
      const until = 'level' in change ? { until: inSeconds(seconds) } : {};
      publish('notify.apps', topic('notify.apps').data.map((app) => (app.id === key ? { ...app, ...change, ...until } : app)));
      return {};
    }

    function chooseQuietTimes({ while_sharing: sharing, ...night }) {
      update('notify', (all) => ({
        ...all,
        while_sharing: sharing ?? all.while_sharing,
        night: { on: night.night ?? all.night.on, days: night.night_days ?? all.night.days, from: night.night_from ?? all.night.from, to: night.night_to ?? all.night.to },
      }));
      return {};
    }

    function notify(app, summary, body, glyph = '') {
      const key = `name:${app.toLowerCase()}`;
      const choice = countNote(key, app);
      if (choice.level === 'off') return;
      notifyId += 1;
      const row = { id: notifyId, app, group: app, key, icons: [], picture: null, summary, body, actions: [], default: false,
                    urgency: 1, critical: false, code: null, resident: false, ts: Date.now(), glyph };
      publish('notify.list', [row, ...(topic('notify.list').data ?? [])].slice(0, 50));
      if (choice.level === 'quiet' || (topic('notify').data.dnd && !choice.in_quiet)) return;
      publish('notify.toasts', [{ id: notifyId }, ...(topic('notify.toasts').data ?? [])].slice(0, 3));
      const id = notifyId;
      setTimeout(() => publish('notify.toasts', (topic('notify.toasts').data ?? []).filter((t) => t.id !== id)), 6000);
    }

    function fail(code, msg) {
      return { code, msg };
    }

    let trial = null;

    function bare(value) {
      const { saved, trying, ...rest } = value ?? {};
      return rest;
    }

    function beginTrial() {
      if (trial) return;
      trial = {
        theme: bare(topic('theme').data),
        wallpaper: bare(topic('wallpaper').data),
        original: { ...wallOriginal },
        pointer: clone(topic('pointer').data.in_effect),
      };
    }

    function publishTrying() {
      const t = topic('theme').data;
      publish('theme', { ...bare(t), trying: true, saved: trial.theme });
      publish('wallpaper', { ...bare(topic('wallpaper').data), saved: trial.wallpaper });
    }

    function withAccent(theme, role) {
      const base = data.schemes[theme.scheme] ?? theme;
      const colour = role ? base.colors[role] : base.colors.accent;
      if (!colour) return theme;
      const hex = colour.replace('#', '');
      const [r, g, b] = [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16));
      const palette = (base.palette ?? theme.palette ?? []).slice();
      const at = (data.schemes[theme.scheme]?.palette ?? []).indexOf(base.colors.accent);
      if (at >= 0) palette[at] = colour;
      return merge(theme, { accent: role ?? '', colors: { accent: colour, border_glow: `rgba(${r}, ${g}, ${b}, 0.682)` }, palette });
    }

    const DEFAULT_ORIGINAL = { path: '/demo/olympus-mons.jpg', origin: '', name: 'olympus mons', madeFor: ['mars'], depth: '/demo/olympus-mons-depth.png' };
    let wallOriginal = { ...DEFAULT_ORIGINAL };
    let wallJob = 0;

    function recolours(original, scheme) {
      const rules = topic('wallpaper').data.recolours ?? {};
      return original.madeFor?.includes(scheme) ? rules.made_for_scheme === true : rules.other === true;
    }

    function depthOf(original) {
      return { file: original.depth ?? '/demo/depth-generic.png', verdict: 'ready' };
    }

    async function applyWallpaper(strength) {
      const job = ++wallJob;
      const theme = topic('theme').data;
      const w = topic('wallpaper').data;
      const level = strength ?? w.strength ?? w.default_strength ?? 0.85;
      const recolour = w.follow !== false && recolours(wallOriginal, theme.scheme);
      update('wallpaper', (x) => ({ ...x, busy: true }));
      let file = wallOriginal.path;
      try {
        if (recolour) file = await hooks.recolour(wallOriginal.path, theme.palette ?? [], level);
      } catch (e) {
        console.warn('recolour', e);
        file = wallOriginal.path;
      }
      if (job !== wallJob) return;
      update('wallpaper', (x) => ({ ...x, busy: false, file, recolour: recolour && file !== wallOriginal.path, strength: level,
                                     origin: wallOriginal.origin, name: wallOriginal.name, depth: depthOf(wallOriginal) }));
    }

    function pictureByUrl(url) {
      for (const cat of Object.values(walls.catalogs)) {
        const found = cat.pictures.find((p) => p.url === url);
        if (found) return found;
      }
      return null;
    }

    async function wallpaperFrom(args) {
      await wallsLoading;
      if (args.url) {
        const pic = pictureByUrl(args.url) ?? { name: args.url.split('/').pop().replace(/\.[^.]+$/, ''), origin: args.url, made_for: [] };
        const ext = (/\.(png|jpe?g|webp)$/i.exec(args.url)?.[1] ?? 'jpg').toLowerCase();
        const path = `/demo/picked/${hash(args.url)}.${ext}`;
        await hooks.download(args.url, path);
        return { path, origin: pic.origin, name: pic.name.replace(/[-_]/g, ' '), madeFor: pic.made_for ?? [] };
      }
      if (args.path) {
        const name = args.path.split('/').pop().replace(/\.[^.]+$/, '');
        return { path: args.path, origin: args.path, name, madeFor: [] };
      }
      throw fail('bad_request', 'url or path');
    }

    function pointerAsked(change) {
      const p = topic('pointer').data;
      const effect = p.in_effect;
      const theme = p.themes.find((t) => t.id === (change.theme ?? effect.theme));
      if (!theme) throw fail('not_found', 'no such pointer');
      let colour = change.colour ?? (change.fill || change.outline ? 'custom' : effect.colour);
      if (colour !== 'custom' && !theme.colours.some((c) => c.id === colour)) colour = theme.colours[0].id;
      const next = { theme: theme.id, colour, size: change.size ? Math.round(change.size) : effect.size };
      if (colour === 'custom') {
        next.fill = change.fill ?? effect.fill ?? theme.colours[0].dot[0];
        next.outline = change.outline ?? effect.outline ?? theme.colours[0].dot[1];
      }
      return next;
    }

    async function pointerPictures(theme, colour) {
      await wallsLoading;
      const p = topic('pointer').data;
      const entry = p.themes.find((t) => t.id === theme);
      const pictures = walls.pointers[`${theme}/${colour}`] ?? walls.pointers[`${theme}/${entry?.colours[0]?.id}`];
      if (!pictures) throw fail('unavailable', `${entry?.name ?? theme} couldn't be downloaded.`);
      await Promise.all(['arrow', 'hand', 'text'].map((k) => hooks.ensureFile(pictures[k])));
      return pictures;
    }

    async function showPointer() {
      const effect = topic('pointer').data.in_effect;
      try {
        const pictures = await pointerPictures(effect.theme, effect.colour);
        hooks.cursor?.(pictures, effect.size ?? 24);
      } catch {}
    }

    function wsLabel(n) {
      const bar = topic('bar').data;
      if (bar.numbering === 'from_one') return String(n);
      if (n !== 1) return String(n - 1);
      return (bar.zero_icons ?? []).find((z) => z.key === bar.zero_icon)?.glyph ?? '';
    }

    function barSlots() {
      const slots = [];
      for (let n = 1; n <= WORKSPACES; n++) {
        slots.push({ id: String(n), num: n, label: wsLabel(n), active: n === activeWs, empty: !(wsWindows.get(n) > 0) });
      }
      return slots;
    }

    function refreshWorkspaces() {
      publishFamily('hypr.bar/', barSlots);
      const mon = topic('hypr.monitors').data?.[0];
      if (mon) publish('hypr.monitors', [{ ...mon, active_ws: activeWs }]);
      publish('hypr.workspaces', barSlots().map((s) => ({ id: s.id, num: s.num, name: String(s.num), monitor: mon?.id ?? '', windows: wsWindows.get(s.num) ?? 0 })));
    }

    function focusWorkspace(num) {
      const target = Math.max(1, Math.min(WORKSPACES, num));
      activeWs = target;
      hooks.workspace?.(activeWs);
      refreshWorkspaces();
    }

    function swipe(shift) {
      const direction = shift > 0 ? 1 : -1;
      const to = activeWs + direction;
      hooks.swipe?.(shift);
      publish('hypr.swipe', { phase: 'move', monitor: monitorId, from: activeWs, to: to >= 1 && to <= WORKSPACES ? to : activeWs, shift });
    }

    function swipeEnd(shift, speed) {
      const projected = shift + speed * 0.15;
      const direction = projected > 0 ? 1 : -1;
      const target = Math.abs(projected) >= 0.5 ? activeWs + direction : activeWs;
      focusWorkspace(target >= 1 && target <= WORKSPACES ? target : activeWs);
      publish('hypr.swipe', { phase: 'end', monitor: monitorId });
    }

    function rise(phase, travel, speed) {
      publish('hypr.rise', { phase, fingers: 4, travel, speed, super: false });
    }

    function desktopWindows() {
      try {
        return JSON.parse(hooks.windows?.() ?? '{}');
      } catch {
        return {};
      }
    }

    function countWindows() {
      const seen = desktopWindows();
      if (!seen.windows) return;
      wsWindows.clear();
      for (const w of seen.windows) wsWindows.set(w.ws, (wsWindows.get(w.ws) ?? 0) + 1);
      refreshWorkspaces();
    }

    function wsKey(n) {
      return topic('bar').data.numbering === 'from_one' ? String(n) : String(n - 1);
    }

    function arrangementOf(w, h, scale) {
      const pw = Math.round(w * scale), ph = Math.round(h * scale);
      return { things: [{ id: 'web', connector: 'WEB-1', name: 'This browser tab', label: 'Browser', detail: `${pw} × ${ph}`, internal: true,
        use: 'main', x: 0, y: 0, width: w, height: h, sizes: [{ scale, width: w, height: h }], size: scale, best: scale,
        resolutions: [{ key: `${pw}x${ph}`, width: pw, height: ph }], resolution: `${pw}x${ph}`, rates: [60], rate: 60, rotation: 0,
        smooth: { capable: false, on: false, at_next_login: false }, colour: 'true', depth: 8, hdr: { capable: false, on: false },
        workspaces: 'any', backlight: true }],
        devices: [], paired: [], mirroring: false, trying: null,
        choices: { lid: 'sleep', new_screen: 'extend', remember: true, quiet_while_mirroring: true } };
    }

    function overviewModel() {
      const seen = desktopWindows();
      const all = (seen.windows ?? []).slice().reverse();
      const width = seen.width ?? Math.round(innerWidth), height = seen.height ?? Math.round(innerHeight);
      const workspaces = [];
      for (let n = 1; n <= WORKSPACES; n++) {
        workspaces.push({ num: n, label: wsLabel(n), key: wsKey(n), new: false, hidden: { before: 0, after: 0 },
          windows: all.filter((w) => w.ws === n).map((w) => ({ address: w.address, stable_id: w.stable_id, title: w.title, class: w.class,
            x: w.x, y: w.y, w: w.w, h: w.h, floating: true, fullscreen: false })) });
      }
      return { monitor: monitorId, width, height, pixel_width: Math.round(width * (devicePixelRatio || 1)),
               reserved: seen.reserved ?? [0, 0, 0, 0], active: activeWs, rounding: 14, workspaces };
    }

    function itemsOf(bar) {
      return bar.items ?? { start: [], end: [] };
    }

    function placesOf(bar) {
      const { start, end } = itemsOf(bar);
      const group = (ids) => (ids.length ? [ids.slice()] : []);
      let places;
      if (bar.workspaces === 'left') places = { left: [['workspaces']], middle: [], right: group([...start, ...end]) };
      else if (bar.workspaces === 'right') places = { left: group([...start, ...end]), middle: [], right: [['workspaces']] };
      else places = { left: group(start), middle: [['workspaces']], right: group(end) };
      if (bar.logo === 'right') {
        const last = places.right[places.right.length - 1];
        if (last && last[0] !== 'workspaces') last.push('notifications');
        else places.right.push(['notifications']);
      } else {
        const first = places.left[0];
        if (first && first[0] !== 'workspaces') first.unshift('notifications');
        else places.left.unshift(['notifications']);
      }
      return places;
    }

    const DEFAULT_ITEMS = clone(data.topics.bar?.data?.items ?? { start: [], end: [] });

    function audioView(a) {
      const level = (section, kind) => {
        if (!section) return section;
        const glyph = kind === 'source' ? (section.muted ? MIC_OFF : MIC)
          : section.muted || section.volume <= 0.005 ? VOLUME_OFF : VOLUME[section.volume < 0.34 ? 0 : section.volume < 0.67 ? 1 : 2];
        return { ...section, label: section.label ?? section.name, percent: `${Math.round(section.volume * 100)}%`, glyph,
                 tip: section.muted ? 'Unmute' : 'Mute', listed: true };
      };
      const sink = level(a.sink, 'sink');
      const bar = sink.muted ? { glyph: BAR_MUTED, tooltip: 'Muted' }
        : { glyph: BAR_VOLUME[sink.volume * 3 - 1e-9 >= 2 ? 2 : sink.volume * 3 - 1e-9 >= 1 ? 1 : 0], tooltip: `Volume: ${Math.round(sink.volume * 100)}%` };
      return { ...a, missing: false, sink, source: level(a.source, 'source'), bar };
    }

    function setAudio(change) {
      const a = topic('audio').data;
      const key = change.kind === 'source' || change.node === a.source?.node ? 'source' : 'sink';
      const dev = { ...a[key] };
      if (change.volume !== undefined) {
        dev.volume = Math.max(0, Math.min(1, change.volume));
        if (dev.muted && change.volume > 0 && change.mute === undefined) dev.muted = false;
      }
      if (change.mute !== undefined) dev.muted = change.mute;
      publish('audio', audioView({ ...a, [key]: dev }));
      return dev;
    }

    function devicesWithGlyphs(rows, kind) {
      return rows.map((r) => ({ ...r, glyph: kind === 'source' ? MIC : DEVICE_GLYPHS[r.icon?.replace('audio-', '')] ?? SPEAKER }));
    }

    function vpnPlaces() {
      const here = topic('vpn').data.here ?? '';
      const rows = [];
      for (const [cc, title, cities] of VPN_COUNTRIES) {
        const country = `country/${cc}`;
        rows.push({ id: country, kind: 'country', provider: 'Mullvad', title, glyph: EARTH, search: `${title} ${cc} ${cities.map((c) => c[1]).join(' ')}`.toLowerCase(),
                    cities: cities.length, here: here.startsWith(`server/${cc}-`), pending: false, value: cities.length > 1 ? `${cities.length} cities` : cities[0][1] });
        for (const [code, city] of cities) {
          rows.push({ id: `city/${cc}-${code}`, kind: 'city', parent: country, provider: 'Mullvad', title: city, glyph: '',
                      search: `${city} ${title}`.toLowerCase(), cities: 0, here: here.startsWith(`server/${cc}-${code}`), pending: false, value: '' });
        }
      }
      return rows;
    }

    function vpnTo(place, on) {
      const v = topic('vpn').data;
      const cc = (/(?:country|city|server)\/([a-z]{2})/.exec(place ?? v.target ?? '') ?? [])[1] ?? 'nl';
      const [, country, cities] = VPN_COUNTRIES.find((c) => c[0] === cc) ?? VPN_COUNTRIES[0];
      const cityCode = (/city\/[a-z]{2}-([a-z]{3})/.exec(place ?? '') ?? [])[1] ?? cities[0][0];
      const city = cities.find((c) => c[0] === cityCode)?.[1] ?? cities[0][1];
      const server = `server/${cc}-${cityCode}-wg-001`;
      const title = cities.length > 1 ? `${country}, ${city}` : country;
      if (!on) {
        publish('vpn', { ...v, kind: 'off', power: false, line: 'Not connected', badge_on: false, ip: '—', location: 'Not protected',
                         bar: { alt: 'off', class: 'off', glyph: '󰒙', tooltip: 'VPN off' } });
        return;
      }
      publish('vpn', { ...v, kind: 'connecting', power: true, line: 'Connecting…', target: server, target_title: title,
                       server: { glyph: EARTH, title, value: 'Mullvad' }, bar: { alt: 'on', class: 'connecting', glyph: '󰦝', tooltip: `Connecting to ${title}` } });
      const started = Date.now();
      setTimeout(() => {
        const w = topic('vpn').data;
        if (w.target !== server || w.kind !== 'connecting') return;
        publish('vpn', { ...w, kind: 'on', here: server, line: 'Connected · 0:00', badge_on: true, location: `${city}, ${country}`,
                         ip: `185.${65 + cc.charCodeAt(0) % 60}.${134 + cc.charCodeAt(1) % 100}.${10 + cityCode.length * 7}`,
                         bar: { alt: 'on', class: 'on', glyph: '󰦝', tooltip: `Connected to ${title}` }, since: started });
        if (subscribed.has('vpn.places')) publish('vpn.places', vpnPlaces());
      }, 1100);
    }

    function storePage(id) {
      const page = store?.apps[id];
      if (page) return { ...page, ...(installs.get(id) ?? {}) };
      return { ready: !!store, id, missing: true };
    }

    function rowsWithState(rows) {
      return rows.map((r) => (installs.has(r.id) ? { ...r, state: 'installed' } : r));
    }

    const installs = new Map();
    let storeSuggested = false;
    let storeTick = null;

    function loadStore() {
      if (!storeLoading) {
        storeLoading = hooks.fetchJson('demo-store.json').then((s) => {
          store = s;
          publish('store', { backend: 'ready', online: true, catalog: { ready: true, built: now() }, other_pm: false, half_done: false, news_blocking: false });
          publish('store.categories', s.categories);
          publish('store.today', { ...s.today, date: new Date().toISOString().slice(0, 10) });
          publish('store.recent', s.recent);
          for (const name of subscribed) {
            if (name.startsWith('store.category/')) publish(name, rowsWithState(s.lists[name.slice(15)] ?? []));
            if (name.startsWith('store.app/')) publish(name, storePage(name.slice(10)));
          }
        });
      }
      return storeLoading;
    }

    function installedRows() {
      return [...installs.keys()].map((id) => store?.apps[id]).filter(Boolean)
        .map((p) => ({ id: p.id, name: p.name, summary: p.summary, icon: p.icon, glyph: p.glyph ?? '', package: p.package, source: p.source,
                       desktop: null, state: 'installed', size: 98000000 }));
    }

    function publishInstalled() {
      const rows = installedRows();
      publish('store.installed', { count: rows.length, updates: { count: 0, apps: 0, system: 0, bytes: 0, restart: false }, summary: 'Up to date' });
      publish('store.installed.rows', rows);
    }

    function storeRowsMatching(text) {
      const q = text.trim();
      if (!q || !store) return [];
      const out = [];
      const query = q.toLowerCase();
      for (const page of Object.values(store.apps)) {
        const name = page.name.toLowerCase();
        const score = name === query ? 0 : name.startsWith(query) ? 1 : matches(q, page.name) ? 2 : matches(q, `${page.summary} ${page.package}`) ? 3 : -1;
        if (score >= 0) out.push([score, page]);
      }
      out.sort((a, b) => a[0] - b[0] || a[1].name.localeCompare(b[1].name));
      const seen = new Set();
      return out.filter(([, p]) => {
        const key = `${p.name}\u0000${p.summary}`.toLowerCase();
        if (seen.has(key)) return false;
        seen.add(key);
        return true;
      }).map(([, p]) => ({ id: p.id, name: p.name, summary: p.summary, icon: p.icon, glyph: p.glyph ?? '', package: p.package,
                                   source: p.source, desktop: null, state: installs.has(p.id) ? 'installed' : 'available' }));
    }

    function findApp(name) {
      if (!store) return null;
      const q = name.toLowerCase();
      return Object.values(store.apps).find((p) => p.package === q || p.id.toLowerCase() === q || p.name.toLowerCase() === q)
        ?? storeRowsMatching(name)[0] ?? null;
    }

    function settingsHits(text, limit) {
      const q = text.trim();
      if (!q) return [];
      const hits = [];
      for (const row of data.settingsIndex ?? []) {
        const hay = `${row.title} ${(row.words ?? []).join(' ')}`;
        if (matches(q, row.title)) hits.push([0, row]);
        else if (matches(q, hay)) hits.push([1, row]);
      }
      hits.sort((a, b) => a[0] - b[0]);
      return hits.slice(0, limit).map(([score, r]) => ({ page: r.page, page_name: pageNames.get(r.page), title: r.title, score: 1 - score * 0.3 }));
    }

    function launcherRows(text) {
      const q = text.trim();
      const rows = [];
      if (!q) return rows;
      const value = calc(q);
      if (value !== null) {
        rows.push({ alt_hint: null, caption: 'Calculator', confirm: null, id: 'calc',
                    lead: { glyph: '󰃬', running: false }, note: false, prose: false, sub: q, title: value });
      }
      for (const app of APPS) {
        if (matches(q, `${app.title} ${app.words}`)) rows.push({ alt_hint: null, caption: 'App', confirm: null, id: app.id,
          lead: { glyph: app.glyph, running: false }, note: false, prose: false, sub: null, title: app.title });
      }
      for (const hit of settingsHits(q, 3)) {
        rows.push({ alt_hint: null, caption: hit.title === hit.page_name ? 'Settings' : `Settings › ${hit.page_name}`, confirm: null,
                    id: `page:${hit.page}:${hit.title}`, lead: { glyph: '󰒓', running: false }, note: false, prose: false, sub: null, title: hit.title });
      }
      for (const app of storeRowsMatching(q).slice(0, 3)) {
        rows.push({ alt_hint: null, caption: 'Store', confirm: null, id: `store:${app.id}`,
                    lead: typeof app.icon === 'string' && app.icon ? { path: app.icon.replace(/^file:\/\//, ''), running: false } : { glyph: '󰏓', running: false },
                    note: false, prose: false, sub: app.summary, title: app.name });
      }
      rows.push({ alt_hint: null, caption: 'Web', confirm: null, id: 'web:search', lead: { glyph: '', running: false },
                  note: false, prose: false, sub: 'Search the web', title: q });
      return rows.slice(0, 9);
    }

    function openApp(app, page = '') {
      hooks.open?.(app, page);
      wsWindows.set(activeWs, (wsWindows.get(activeWs) ?? 0) + 1);
      refreshWorkspaces();
    }

    function settingsOpen(page, row) {
      const opens = (topic('settings.page').data.opens ?? 0) + 1;
      publish('settings.page', { page: page ?? '', row: row ?? '', opens });
      openApp('settings', '');
    }

    function trySoundEffective(s) {
      const effective = {};
      for (const [event, fallback] of Object.entries(s.defaults ?? {})) {
        const pick = s.picks?.[event];
        effective[event] = pick ?? (fallback === 'none' ? 'none' : s.theme);
      }
      return { ...s, effective };
    }

    const SPACINGS = { none: [0, 0], compact: [3, 8], roomy: [6, 16] };
    function applyGaps() {
      const [inner, outer] = SPACINGS[topic('windows').data?.spacing?.choice] ?? SPACINGS.compact;
      hooks.gaps?.(inner, outer);
    }

    function windowsChange(w, args) {
      const out = clone(w);
      for (const key of ['press', 'throw', 'shake']) if (key in args) out[key] = { ...(out[key] ?? {}), on: !!args[key] };
      if ('focus_follows_pointer' in args) out.focus_follows_pointer = !!args.focus_follows_pointer;
      if ('spacing' in args) out.spacing = { ...(out.spacing ?? {}), choice: args.spacing };
      if ('throw_carry' in args) out.throw = { ...(out.throw ?? {}), carry: args.throw_carry };
      if ('glass' in args) {
        out.glass.choice = args.glass;
        if (out.glass.presets?.[args.glass]) Object.assign(out.glass, out.glass.presets[args.glass]);
      }
      for (const key of ['focused', 'others', 'blur', 'darken', 'bend', 'rim']) {
        if (`glass_${key}` in args) {
          out.glass[key] = args[`glass_${key}`];
          if (!('glass' in args)) out.glass.choice = 'custom';
        }
      }
      if ('glass_focused' in args || 'glass' in args) {
        const ground = Math.round(Math.max(out.panel_glass?.least_ground ?? 45, Math.min(100, 85 + (out.glass.focused - 93) * 3.6)));
        out.glass.ground = ground;
        out.glass.others_ground = Math.round(Math.max(out.panel_glass?.least_ground ?? 45, Math.min(100, 85 + (out.glass.others - 93) * 3.6)));
        if (out.panel_glass?.choice === 'follow') Object.assign(out.panel_glass, { ground, darken: out.glass.darken, bend: out.glass.bend, rim: out.glass.rim });
      }
      if ('panel_glass' in args) {
        out.panel_glass.choice = args.panel_glass;
        if (args.panel_glass === 'follow') Object.assign(out.panel_glass, { ground: out.glass.ground, darken: out.glass.darken, bend: out.glass.bend, rim: out.glass.rim });
        else if (out.panel_glass.presets?.[args.panel_glass]) Object.assign(out.panel_glass, out.panel_glass.presets[args.panel_glass]);
      }
      for (const key of ['ground', 'darken', 'bend', 'rim']) {
        if (`panel_${key}` in args) {
          out.panel_glass[key] = args[`panel_${key}`];
          if (!('panel_glass' in args)) out.panel_glass.choice = 'custom';
        }
      }
      if ('solid_apps' in args) out.solid_apps = args.solid_apps.map((c) => out.solid_apps.find((r) => r.class === c) ?? { class: c, name: c, icon: '' });
      return out;
    }

    const handlers = {
      'core.ping': () => ({}),
      'ui.shown': () => ({}),
      'ui.pref.set': () => ({}),
      'launcher.query': ({ gen, text }) => {
        launcherRev += 1;
        publish('launcher.results', { armed: [], gen, keep: true, pending: false, rev: launcherRev, rows: launcherRows(text ?? '') });
        if (!store) loadStore().then(() => {
          if (topic('launcher.results').data.gen !== gen) return;
          launcherRev += 1;
          publish('launcher.results', { armed: [], gen, keep: true, pending: false, rev: launcherRev, rows: launcherRows(text ?? '') });
        });
        return {};
      },
      'launcher.activate': ({ row }) => {
        const app = APPS.find((a) => a.id === row);
        if (app) openApp(...app.open);
        else if (row.startsWith('page:')) {
          const [, page, ...title] = row.split(':');
          settingsOpen(page, title.join(':') === pageNames.get(page) ? '' : title.join(':'));
        } else if (row.startsWith('store:')) {
          openApp('store', '');
          hooks.storeShow?.(store?.apps[row.slice(6)]?.name ?? row.slice(6));
        } else if (row === 'web:search') {
          const q = (topic('launcher.results').data.rows ?? []).find((r) => r.id === row)?.title ?? '';
          hooks.web?.(q);
        } else if (row === 'calc') {
          const value = (topic('launcher.results').data.rows ?? []).find((r) => r.id === 'calc')?.title ?? '';
          hooks.copy?.(value);
        }
        return { close: true };
      },
      'handlers.set_role': ({ role, app }) => {
        update('handlers.defaults', (d) => ({ roles: d.roles.map((r) => r.role === role ? { ...r, app: r.choices.find((c) => c.id === app) ?? r.app, elsewhere: [] } : r) }));
        return {};
      },
      'settings.open': ({ page, row }) => { settingsOpen(page, row); return {}; },
      'settings.toggle': () => { settingsOpen(); return {}; },
      'settings.close': () => ({}),
      'settings.search': ({ query }) => ({ results: settingsHits(query ?? '', 30) }),
      'store.open': ({ app } = {}) => {
        loadStore();
        openApp('store', '');
        if (app) storeLoading.then(() => hooks.storeShow?.(findApp(app)?.name ?? app));
        return {};
      },
      'store.toggle': () => { loadStore(); openApp('store', ''); return {}; },
      'store.close': () => ({}),
      'store.follow': () => ({}),
      'spawn.open': ({ uri }) => { if (/^https?:/.test(uri ?? '')) hooks.web?.(null, uri); return {}; },
      'theme.try': (args) => {
        beginTrial();
        const t = topic('theme').data;
        let next = bare(t);
        const schemeChanged = args.scheme && data.schemes[args.scheme] && args.scheme !== t.scheme;
        if (args.scheme && data.schemes[args.scheme]) {
          next = bare({ ...data.schemes[args.scheme], accent: t.accent ?? '' });
          if (next.accent) next = withAccent(next, next.accent);
        } else if ('accent' in args) {
          next = withAccent(next, args.accent);
        }
        publish('theme', { ...next, trying: true, saved: trial.theme });
        publishTrying();
        if (schemeChanged) applyWallpaper();
        return {};
      },
      'theme.set': (args) => {
        handlers['theme.try'](args);
        handlers['settings.save']();
        return {};
      },
      'settings.save': () => {
        if (!trial) return {};
        trial = null;
        publish('theme', { ...bare(topic('theme').data), trying: false });
        publish('wallpaper', bare(topic('wallpaper').data));
        update('pointer', (p) => ({ ...p, saved: clone(p.in_effect) }));
        return {};
      },
      'settings.revert': () => {
        if (!trial) return {};
        const was = trial;
        trial = null;
        wallJob += 1;
        wallOriginal = was.original;
        publish('theme', { ...was.theme, trying: false });
        publish('wallpaper', was.wallpaper);
        update('pointer', (p) => ({ ...p, in_effect: was.pointer }));
        showPointer();
        return {};
      },
      'wallpaper.catalog': async ({ repo }) => {
        await wallsLoading;
        const cat = walls.catalogs[repo];
        if (!cat) throw fail('unavailable', 'Offline');
        return cat;
      },
      'wallpaper.thumb': async ({ url }) => {
        await wallsLoading;
        const bundled = walls.thumbs[url];
        if (bundled) {
          await hooks.ensureFile(bundled);
          return { path: bundled };
        }
        return { path: await hooks.thumb(url, `/demo/thumbs/${hash(url)}.jpg`) };
      },
      'wallpaper.try': async (args) => {
        beginTrial();
        publishTrying();
        update('wallpaper', (w) => ({ ...w, busy: true }));
        try {
          wallOriginal = await wallpaperFrom(args);
        } catch (e) {
          update('wallpaper', (w) => ({ ...w, busy: false }));
          throw e.code ? e : fail('unavailable', "Couldn't download the picture");
        }
        await applyWallpaper(args.strength);
        publishTrying();
        return {};
      },
      'wallpaper.set': async (args) => {
        wallOriginal = await wallpaperFrom(args);
        await applyWallpaper(args.strength);
        return {};
      },
      'wallpaper.strength': async ({ value }) => { await applyWallpaper(value); return {}; },
      'wallpaper.follow': ({ on }) => { update('wallpaper', (w) => ({ ...w, follow: !!on })); applyWallpaper(); return {}; },
      'wallpaper.favourite': ({ scheme, url, on }) => {
        update('wallpaper', (w) => {
          const fav = { ...(w.favourites ?? {}) };
          const rows = (fav[scheme] ?? []).filter((r) => r.url !== url);
          const pic = pictureByUrl(url);
          if (on && pic) rows.push(pic);
          fav[scheme] = rows;
          return { ...w, favourites: fav };
        });
        return {};
      },
      'wallpaper.choose': async () => {
        const picked = await hooks.chooseFile('image/*');
        if (!picked) return { cancelled: true };
        const path = `/home/visitor/Pictures/${picked.name}`;
        hooks.writeFile(path, picked.bytes);
        return { path };
      },
      'pointer.pictures': async ({ theme, colour }) => {
        const pictures = await pointerPictures(theme, colour);
        return { ...pictures, custom: false };
      },
      'pointer.try': (change) => {
        beginTrial();
        const next = pointerAsked(change);
        update('pointer', (p) => ({ ...p, in_effect: next }));
        publishTrying();
        showPointer();
        return {};
      },
      'pointer.preview': ({ size }) => { hooks.cursorSize?.(size); return {}; },
      'terminal.prompt': ({ id }) => {
        if (!(topic('terminal.prompts').data.prompts ?? []).some((p) => p.id === id)) throw fail('not_found', 'no such prompt');
        publish('terminal', { prompt: id }, true);
        return {};
      },
      'terminal.set': (args) => { publish('terminal', args, true); return {}; },
      'windows.set': (args) => { update('windows', (w) => windowsChange(w, args)); applyGaps(); return {}; },
      'windows.open_apps': () => ({ apps: [{ class: 'firefox', name: 'Firefox', icon: '' }, { class: 'com.mitchellh.ghostty', name: 'Ghostty', icon: '' }] }),
      'bar.set': (args) => {
        update('bar', (b) => {
          const next = { ...b, ...args };
          next.items = args.items ? clone(args.items) : b.items;
          next.places = placesOf(next);
          next.moved = next.workspaces !== 'middle' || next.logo !== 'left' || JSON.stringify(next.items) !== JSON.stringify(DEFAULT_ITEMS);
          return next;
        });
        refreshWorkspaces();
        return {};
      },
      'bar.reset_places': () => {
        update('bar', (b) => {
          const next = { ...b, workspaces: 'middle', logo: 'left', items: clone(DEFAULT_ITEMS), moved: false };
          next.places = placesOf(next);
          return next;
        });
        return {};
      },
      'corners.set': (args) => { update('corners', (c) => ({ ...c, ...Object.fromEntries(Object.entries(args).filter(([, v]) => v !== null)) })); return {}; },
      'fonts.set': async ({ kind, id }) => {
        const entry = (topic('fonts.catalog').data[kind] ?? []).find((f) => f.id === id);
        if (!entry) throw fail('not_found', `no ${kind} font ${id}`);
        if (!entry.preview) {
          update('fonts', (f) => ({ ...f, [kind]: { id: entry.id, family: entry.family } }));
          return {};
        }
        update('fonts', (f) => ({ ...f, busy: kind }));
        try {
          const path = `/home/visitor/.local/share/fonts/mars/${kind}/${decodeURIComponent(entry.preview.split('/').pop())}`;
          await hooks.download(entry.preview, path);
          update('fonts', (f) => {
            const { busy, ...rest } = f;
            return { ...rest, [kind]: { id: entry.id, family: entry.family, file: path } };
          });
        } catch {
          update('fonts', (f) => { const { busy, ...rest } = f; return rest; });
          throw fail('failed', `Couldn't download ${entry.family}`);
        }
        return {};
      },
      'fonts.choose': async ({ kind }) => {
        const picked = await hooks.chooseFile('.ttf,.otf');
        if (!picked) return { cancelled: true };
        const path = `/home/visitor/.local/share/fonts/mars/${kind}/${picked.name}`;
        hooks.writeFile(path, picked.bytes);
        const family = picked.name.replace(/\.(ttf|otf)$/i, '').replace(/[-_](Regular|Bold|Medium|VariableFont.*)$/i, '');
        update('fonts', (f) => ({ ...f, [kind]: { id: 'file', family, file: path } }));
        return { family };
      },
      'sounds.theme': ({ id }) => { update('sounds', (s) => trySoundEffective({ ...s, theme: id })); return {}; },
      'sounds.pick': ({ event, id }) => {
        update('sounds', (s) => {
          const picks = { ...(s.picks ?? {}) };
          if (id === null || id === undefined) delete picks[event];
          else picks[event] = id;
          return trySoundEffective({ ...s, picks });
        });
        return {};
      },
      'sounds.volume': ({ group, level }) => { update('sounds', (s) => ({ ...s, volumes: { ...s.volumes, [group]: level } })); return {}; },
      'sounds.preview': () => { hooks.chime?.(); return {}; },
      'idle.set': (args) => { publish('idle', args, true); return {}; },
      'input.set': (args) => { publish('input', args, true); return {}; },
      'input.layouts': () => ({ layouts: [{ layout: 'us', variant: '', name: 'English (US)' }, { layout: 'gb', variant: '', name: 'English (UK)' },
                                          { layout: 'de', variant: '', name: 'German' }, { layout: 'fr', variant: '', name: 'French' },
                                          { layout: 'es', variant: '', name: 'Spanish' }, { layout: 'us', variant: 'dvorak', name: 'English (Dvorak)' },
                                          { layout: 'us', variant: 'colemak', name: 'English (Colemak)' }, { layout: 'in', variant: 'eng', name: 'Indian (English)' }] }),
      'gamemode.set': setGames,
      'gamemode.reset': ({ game }) => { updateGame(game, () => ({ own: null })); return {}; },
      'gamemode.change_steam': changeSteam,
      'apps.browser': (args) => {
        update('apps', (a) => {
          const b = clone(a.browser);
          if ('follow_theme' in args) b.follow_theme = args.follow_theme;
          if ('translucent' in args) b.translucent = args.translucent;
          if ('sites' in args) b.sites.on = args.sites;
          if (args.site) b.sites.list = b.sites.list.map((s) => (s.id === args.site.id ? { ...s, on: args.site.on } : s));
          return { ...a, browser: b };
        });
        return {};
      },
      'region.set': (args) => { publish('hours24' in args || 'week_start' in args ? 'region' : 'region.page', args, true); return {}; },
      'users.set_name': ({ name }) => { update('users/all', (u) => ({ ...u, me: { ...u.me, full_name: name } })); return {}; },
      'users.set_picture': async () => {
        const picked = await hooks.chooseFile('image/*');
        if (!picked) return { cancelled: true };
        const path = `/home/visitor/.face-${hash(picked.name)}`;
        hooks.writeFile(path, picked.bytes);
        update('users/all', (u) => ({ ...u, me: { ...u.me, picture: path } }));
        return { path };
      },
      'display.brightness': ({ level, value, step }) => {
        update('display', (d) => {
          const b = { ...d.backlight };
          const next = level ?? (value !== undefined ? value / 100 : b.level + (step ?? 0));
          b.level = Math.max(0.05, Math.min(1, next));
          b.percent = Math.round(b.level * 100);
          b.value = b.percent;
          return { ...d, backlight: b };
        });
        hooks.brightness?.(topic('display').data.backlight.level);
        return {};
      },
      'display.nightlight': (args = {}) => {
        update('display', (d) => {
          const flip = Object.keys(args).length === 0 || args.on === 'toggle';
          return { ...d, nightlight: { ...d.nightlight, ...args, on: flip ? !d.nightlight.on : args.on ?? d.nightlight.on } };
        });
        const night = topic('display').data.nightlight;
        hooks.warmth?.(night.on ? night.warmth : 0);
        return {};
      },
      'camera.set': (args) => { update('camera', (c) => merge(c, args.values ? { ...args, values: undefined, ...args.values } : args)); return {}; },
      'hypr.focus_workspace': ({ num }) => { focusWorkspace(num); return {}; },
      'hypr.bindings': () => ({ groups: [
        { name: 'Apps', bindings: [
          { description: 'Find anything', combos: [['Alt', 'Space']], demo: 'launcher' },
          { description: 'Open a terminal', combos: [['Alt', 'Enter']], demo: 'open-terminal' },
          { description: 'Close the window', combos: [['Alt', 'W']], demo: 'close' },
        ] },
        { name: 'Workspaces', bindings: [
          { description: 'Go to a workspace', combos: [['Alt', `${wsKey(1)}–${wsKey(WORKSPACES)}`]], demo: 'workspace' },
          { description: 'Next or previous workspace', combos: [['2 fingers', '← →']], demo: 'workspace-next' },
          { description: 'See every workspace', combos: [['Alt', 'Esc'], ['2 fingers', 'Pinch']], demo: 'overview' },
        ] },
        { name: 'Panels', bindings: [
          { description: 'Notifications', combos: [['Alt', 'Q']], demo: 'notifications' },
          { description: 'Clipboard history', combos: [['Alt', 'V']], demo: 'clipboard' },
          { description: 'Show or hide the bar', combos: [['Alt', 'Shift', 'Space']], demo: 'bar' },
          { description: 'Power', combos: [['Ctrl', 'Alt', 'Delete']], demo: 'power' },
        ] },
      ] }),
      'settings.commands': () => ({ groups: [
        { name: 'In this terminal', commands: [
          terminalCommand('fastfetch', 'A look at this Mars', [['fastfetch', 'This Mars in numbers']]),
          terminalCommand('theme', 'Colour schemes', [['theme', 'List every scheme'], ['theme tokyo-night', 'Switch the whole desktop to one']], 'mars-theme'),
          terminalCommand('open', 'Open a Mars app', [['open settings', 'Settings'], ['open store', 'The Store']]),
          terminalCommand('pacman', 'Install a package', [['sudo pacman -S firefox', 'Install it, as on any Arch system']]),
          terminalCommand('ls', 'Look around', [['ls -l', 'Long listing'], ['cd Pictures', 'Move into a folder']], 'eza'),
          terminalCommand('help', 'Everything above, in the terminal', [['help', 'Prints the list']]),
        ] },
      ], keys: [], zsh: false }),
      'about.read': async () => {
        let total = 0, free = 0;
        try {
          const estimate = await navigator.storage.estimate();
          total = estimate.quota ?? 0;
          free = Math.max(0, total - (estimate.usage ?? 0));
        } catch {}
        let gpu = 'WebGL 2';
        try {
          const gl = document.createElement('canvas').getContext('webgl2');
          const info = gl?.getExtension('WEBGL_debug_renderer_info');
          const name = info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : '';
          if (name) gpu = gpuName(name);
        } catch {}
        return { os: { name: 'Mars', version: '1.0 Beta' }, mars: { version: 'web', changes: false, deployed: null }, name: null,
                 device: { name: 'This browser tab', is_board: false }, firmware: null,
                 processor: { name: 'WebAssembly', maker: null, cores: navigator.hardwareConcurrency || 1 },
                 graphics: [{ name: gpu, maker: null, built_in: false }], memory_bytes: (navigator.deviceMemory || 8) * 1073741824,
                 disk: { total, free }, kernel: 'Your browser', hyprland: 'Mars web' };
      },
      'about.report': () => ({ computer: 'Mars web, in a browser tab', errors: '', whole_log: true }),
      'about.report_text': ({ said, computer }) => {
        const text = [`What happened\n${said || '(nothing written yet)'}`, computer ? `This computer\n${computer}` : ''].filter(Boolean).join('\n\n');
        return { text, body: text, link: `https://github.com/marsian83/mars/issues/new?body=${encodeURIComponent(text)}` };
      },
      'about.report_save': () => ({ path: '/home/visitor/Downloads/mars-report.txt', name: 'mars-report.txt', folder: 'Downloads' }),
      'hypr.overview': () => overviewModel(),
      'hypr.focus_window': ({ address }) => {
        const found = (desktopWindows().windows ?? []).find((w) => w.address === address);
        if (found && found.ws !== activeWs) focusWorkspace(found.ws);
        hooks.focusWindow?.(address);
        return {};
      },
      'hypr.move_window': ({ address, num }) => {
        hooks.moveWindow?.(address, num);
        setTimeout(countWindows, 50);
        return {};
      },
      'notify.dismiss': ({ id }) => {
        publish('notify.list', (topic('notify.list').data ?? []).filter((n) => n.id !== id));
        publish('notify.toasts', (topic('notify.toasts').data ?? []).filter((n) => n.id !== id));
        return {};
      },
      'notify.dismiss_latest': () => {
        const [first, ...rest] = topic('notify.toasts').data ?? [];
        if (first) publish('notify.toasts', rest);
        return {};
      },
      'notify.dismiss_all': () => { publish('notify.list', []); publish('notify.toasts', []); return {}; },
      'notify.clear': () => { publish('notify.list', []); publish('notify.toasts', []); return {}; },
      'notify.clear_group': ({ group }) => { publish('notify.list', (topic('notify.list').data ?? []).filter((n) => n.group !== group)); return {}; },
      'notify.dnd': ({ on, for_s: seconds, until }) => {
        update('notify', (all) => {
          const dnd = on === 'toggle' || on === undefined ? !all.dnd : on;
          return { ...all, dnd, dnd_until: !dnd ? null : until === 'morning' ? nextMorning() : inSeconds(seconds), dnd_for: dnd ? until ?? seconds ?? null : null };
        });
        return {};
      },
      'arrangement.choose': (choices) => { update('arrangement', (all) => ({ ...all, choices: { ...all?.choices, ...choices } })); return {}; },
      'notify.app': chooseForApp,
      'notify.choose': chooseQuietTimes,
      'notify.lift': () => ({}),
      'notify.hold': () => ({}),
      'audio.set': (change) => { setAudio(change); return {}; },
      'audio.toggle_mute': ({ kind }) => {
        const a = topic('audio').data;
        const key = kind === 'source' ? 'source' : 'sink';
        setAudio({ kind: key, mute: !a[key].muted });
        return {};
      },
      'audio.nudge': ({ kind, by }) => {
        const a = topic('audio').data;
        const key = kind === 'source' ? 'source' : 'sink';
        const before = a[key].volume;
        const value = Math.max(0, Math.min(1, before + by));
        setAudio({ kind: key, volume: value, mute: false });
        return { value, before, muted: false, push: value === before };
      },
      'audio.default': ({ kind, name }) => {
        const list = kind === 'source' ? 'audio.sources' : 'audio.sinks';
        const rows = topic(list).data.map((r) => ({ ...r, default: r.id === name }));
        publish(list, rows);
        const row = rows.find((r) => r.default);
        if (row) {
          const a = topic('audio').data;
          const key = kind === 'source' ? 'source' : 'sink';
          publish('audio', audioView({ ...a, [key]: { ...a[key], node: row.node, name: row.id, label: row.label } }));
        }
        return {};
      },
      'osd.volume': ({ step }) => {
        const v = topic('audio').data.sink.volume;
        setAudio({ kind: 'sink', volume: v + (step === 'down' ? -0.05 : 0.05), mute: false });
        return {};
      },
      'power.mode': ({ mode, id, name }) => {
        const current = name ?? mode ?? id;
        const label = topic('power.mode').data.profiles?.find((p) => p.id === current)?.label ?? current;
        publish('power.mode', { current, note: `${label} while plugged in` }, true);
        return {};
      },
      'power.cpu_now': () => ({ load: 6, temp: 48 }),
      'power.awake': (args) => { publish('power.awake', { on: !!(args.on ?? !topic('power.awake').data.on) }, true); return {}; },
      ...live.handlers,
      'vpn.up': ({ place } = {}) => { vpnTo(place, true); return {}; },
      'vpn.pick': ({ place }) => { vpnTo(place, true); return {}; },
      'vpn.down': () => { vpnTo(null, false); return {}; },
      'vpn.toggle': () => { vpnTo(null, topic('vpn').data.kind === 'off'); return {}; },
      'vpn.killswitch': ({ on }) => { publish('vpn', { killswitch: !!on }, true); return {}; },
      'vpn.auto': ({ on }) => { publish('vpn', { auto: !!on }, true); return {}; },
      'vpn.lan': ({ on }) => { publish('vpn', { lan: !!on }, true); return {}; },
      'vpn.status': () => ({ kind: topic('vpn').data.kind, text: topic('vpn').data.line }),
      'session.lock': () => { hooks.lock?.(); return {}; },
      'session.sleep': () => { hooks.sleep?.(); return {}; },
      'session.logout': () => { hooks.reload?.(); return {}; },
      'session.reboot': () => { hooks.reload?.(); return {}; },
      'session.poweroff': () => { hooks.reload?.(); return {}; },
      'clipboard.copy': ({ text }) => { hooks.copy?.(text); return {}; },
      'store.query': async ({ gen, text }) => {
        await loadStore();
        const apps = storeRowsMatching(String(text ?? '')).slice(0, 60);
        publish('store.results', { gen, text, apps, packages: [], more: false });
        return {};
      },
      'store.plan': async ({ id, kind }) => {
        await loadStore();
        const page = store.apps[id] ?? findApp(id ?? '');
        if (!page) throw fail('not_found', 'That app is gone');
        const size = 20000000 + (parseInt(hash(page.id), 16) % 180000000);
        return { plan: { id: `plan-${page.id}`, kind: kind ?? 'install', title: `${kind === 'remove' ? 'Remove' : 'Install'} ${page.name}`,
          packages: [{ name: page.package, to: page.releases?.[0]?.version ?? '1.0', source: page.source, reason: 'target', download: size, installed_delta: size * 3 }],
          download: size, installed_delta: size * 3, free: 412000000000, enough_space: true, restart: false,
          system_first: null, aur: [], first_aur: [], news: [], pacnew: 0 } };
      },
      'store.run': ({ plan }) => {
        const planId = String(plan?.id ?? plan ?? '');
        const id = planId.replace(/^plan-/, '');
        const page = store?.apps[id];
        if (!page) throw fail('not_found', 'That plan is gone');
        if (storeTick) throw fail('busy', "The Store is already changing software. Try again when it's done.");
        const removing = installs.has(id);
        let fraction = 0;
        const job = () => ({ id: 'job-1', kind: removing ? 'remove' : 'install', title: `${removing ? 'Removing' : 'Installing'} ${page.name}`, apps: [page.id],
          stage: fraction >= 1 ? 'done' : removing ? 'remove' : fraction > 0.72 ? 'install' : 'download',
          step: fraction > 0.72 && fraction < 1 ? { n: 1, of: 1, package: page.package } : null, fraction: Math.min(1, fraction),
          bytes_done: Math.round(64000000 * Math.min(1, fraction)), bytes_total: 64000000, cancellable: fraction < 0.72,
          outcome: fraction >= 1 ? 'done' : null, error: null, started: now(), ended: fraction >= 1 ? now() : null });
        storeTick = setInterval(() => {
          fraction += 0.045 + Math.random() * 0.04;
          if (fraction >= 1) {
            clearInterval(storeTick);
            storeTick = null;
            if (removing) installs.delete(id);
            else installs.set(id, { installed: { version: page.releases?.[0]?.version ?? '1.0', size: 98000000 }, removable: true,
                                    state: 'installed', desktop: `${id}.desktop`,
                                    button: { label: 'Open', subtitle: page.button?.subtitle ?? 'Arch Linux', disabled: null } });
            publish(`store.app/${id}`, storePage(id));
            publishInstalled();
            notify('Store', `${page.name} is ${removing ? 'removed' : 'installed'}`, 'Pretend, since this is a browser tab. In Mars it really is.', '󰏓');
          }
          publish('store.job', job());
        }, 180);
        publish('store.job', job());
        return { job: 'job-1' };
      },
      'spawn.app': ({ desktop_id: desktop } = {}) => {
        const page = store?.apps[String(desktop ?? '').replace(/\.desktop$/, '')];
        notify('Mars', `${page?.name ?? 'That app'} would open now`, 'Apps stay out of this browser demo. On Mars it opens in its own window.', '󰏓');
        return {};
      },
      'store.cancel': () => {
        if (!storeTick) return {};
        clearInterval(storeTick);
        storeTick = null;
        update('store.job', (job) => ({ ...job, stage: 'canceled', cancellable: false, ended: now() }));
        return {};
      },
      'demo.pacman': async ({ op, names = '' }) => {
        if (op === 'start') {
          if (storeSuggested) return {};
          storeSuggested = true;
          notify('Store', 'Try the Mars Store', 'pacman works as usual. The Store has the same apps with screenshots and one-click installs: press Alt+Space and type store.', '󰏓');
          return {};
        }
        await loadStore();
        const wanted = new Set(names.split(' '));
        for (const page of Object.values(store.apps).filter((app) => wanted.has(app.package))) {
          if (op === 'removed') installs.delete(page.id);
          else installs.set(page.id, { installed: { version: page.releases?.[0]?.version ?? '1.0', size: 98000000 }, removable: true,
                                       state: 'installed', desktop: `${page.id}.desktop`,
                                       button: { label: 'Open', subtitle: page.button?.subtitle ?? 'Arch Linux', disabled: null } });
          publish(`store.app/${page.id}`, storePage(page.id));
        }
        publishInstalled();
        return {};
      },
      'store.dismiss': () => { publish('store.job', {}); return {}; },
      'store.shot': async ({ url }) => {
        await loadStore();
        const path = store.shots[url];
        if (path) {
          await hooks.ensureFile(path);
          return { path };
        }
        if (!url.startsWith('https://raw.githubusercontent.com/')) throw fail('unavailable', "Couldn't load the screenshot");
        const live = `/demo/store/live/${hash(url)}${url.match(/\.(png|jpe?g|webp|gif)$/i)?.[0] ?? '.png'}`;
        try {
          await hooks.download(url, live);
        } catch {
          throw fail('unavailable', "Couldn't load the screenshot");
        }
        return { path: live };
      },
      'store.news_read': () => ({}),
      'store.script': () => { throw fail('unavailable', 'Offline'); },
    };

    Object.assign(handlers, files.handlers);

    function publishScreen() {
      if (!monitorId) return;
      const w = Math.round(innerWidth), h = Math.round(innerHeight), scale = devicePixelRatio || 1;
      const { things } = arrangementOf(w, h, scale);
      publish('arrangement', topic('arrangement').ready ? { ...topic('arrangement').data, things } : arrangementOf(w, h, scale));
      publish('hypr.monitors', [{ id: monitorId, focused: true, x: 0, y: 0, width: Math.round(w * scale), height: Math.round(h * scale),
        transform: 0, scale, logical_width: w, logical_height: h, active_ws: activeWs }]);
    }

    let screenSettling = 0;
    globalThis.addEventListener?.('resize', () => {
      clearTimeout(screenSettling);
      screenSettling = setTimeout(publishScreen, 250);
    });

    function subscribe(name) {
      if (name.startsWith('hypr.bar/') && !monitorId) {
        monitorId = name.slice(9);
        topic('link').data = { present: false };
        topic('link').ready = true;
        publishScreen();
      }
      if (name.startsWith('store')) loadStore();
      if (name === 'vpn.places') topic('vpn.places').data = vpnPlaces();
      if (name === 'vpn.servers') topic('vpn.servers').data = [{ id: 'mullvad', title: 'Mullvad', sub: '537 servers', glyph: EARTH, names: ['mullvad'] }];
      subscribed.add(name);
      if (files.handles(name)) Object.assign(topic(name), { data: files.read(name), ready: true });
      if (name.startsWith('store.category/') && store) topic(name).data = rowsWithState(store.lists[name.slice(15)] ?? []);
      if (name.startsWith('store.app/') && store) topic(name).data = storePage(name.slice(10));
      snap(name);
    }

    function reply(id, result) {
      if (!id) return;
      Promise.resolve(result).then((value) => {
        const body = value ?? {};
        const waiting = hydrated(body);
        if (waiting) return waiting.then(() => emit({ t: 'ok', id, data: body }));
        emit({ t: 'ok', id, data: body });
      }, (e) => emit({ t: 'err', id, code: e?.code ?? 'failed', msg: e?.msg ?? String(e) }));
    }

    function receive(line) {
      let m;
      try { m = JSON.parse(line); } catch { return; }
      if (m.t === 'hello') {
        emit({ ...data.welcome, profile: 'live', session: 'demo' });
        return;
      }
      if (m.t === 'sub') {
        for (const name of m.topics) subscribe(name);
        if (m.id) emit({ t: 'ok', id: m.id, data: {} });
        return;
      }
      if (m.t === 'unsub') {
        for (const name of m.topics) subscribed.delete(name);
        return;
      }
      if (m.t === 'resync') {
        snap(m.topic);
        return;
      }
      if (m.t !== 'cmd') return;
      const handler = handlers[m.do];
      try {
        if (handler) reply(m.id, handler(m.args ?? {}));
        else if (data.replies[m.do]) {
          const r = data.replies[m.do];
          if (m.id) emit(r.t === 'err' ? { ...r, id: m.id } : { t: 'ok', id: m.id, data: r.data ?? {} });
        } else reply(m.id, {});
      } catch (e) {
        if (m.id) emit({ t: 'err', id: m.id, code: e?.code ?? 'failed', msg: e?.msg ?? String(e) });
      }
    }

    live.start();
    update('windows', (w) => ({ ...w, panel_glass: { ...w.panel_glass, ground: 95,
      presets: { ...w.panel_glass.presets, frosted: { ...w.panel_glass.presets.frosted, ground: 95 } } } }));
    update('display', (d) => ({ ...d, nightlight: { on: false, running: true, schedule: 'off', from: '20:00', to: '07:00',
      warmth: 3500, warmth_min: 2000, warmth_max: 6000 } }));
    topics.set('audio', { data: audioView(topic('audio').data), ready: true, seq: 1 });
    topic('audio.sinks').data = devicesWithGlyphs(topic('audio.sinks').data, 'sink');
    topic('audio.sources').data = devicesWithGlyphs(topic('audio.sources').data, 'source');
    topic('wallpaper').data = { ...topic('wallpaper').data, depth: depthOf(wallOriginal) };
    topic('store').data = { backend: 'starting', online: true };
    publish('store.job', {});
    publishInstalled();
    showPointer();

    return {
      firstFiles: () => [topic('wallpaper').data.file, topic('wallpaper').data.depth?.file].filter(Boolean),
      connect(onLine) {
        send = onLine;
        return { send: (text) => text.split('\n').filter(Boolean).forEach((l) => setTimeout(() => receive(l), 0)) };
      },
      command: (verb, args) => handlers[verb]?.(args ?? {}),
      numbering: () => topic('bar').data.numbering ?? 'from_zero',
      workspace: () => activeWs,
      workspaces: WORKSPACES,
      applyGaps,
      focusWorkspace,
      swipe,
      swipeEnd,
      rise,
      loadStore,
      notify,
      publish,
      topic,
    };
  }

  globalThis.createDemoCore = createDemoCore;
})();
