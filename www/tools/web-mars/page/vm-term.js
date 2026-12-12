(() => {
  const BASE = new URL('vm/', location.href);
  const MEMORY = 128 << 20;
  const CHUNK = 60000;
  const encoder = new TextEncoder();

  let host = null;
  let emulator = null;
  let booting = null;
  let live = false;
  let inbox = new Uint8Array(0);
  const waiting = [];
  const sessions = new Map();
  const byMux = new Map();
  const sizes = new Map();

  function frame(type, mux, payload) {
    const out = new Uint8Array(4 + payload.length);
    out[0] = type.charCodeAt(0);
    out[1] = mux;
    out[2] = payload.length & 255;
    out[3] = payload.length >> 8;
    out.set(payload, 4);
    if (live) emulator.bus.send('virtio-console0-input-bytes', out);
    else waiting.push(out);
  }

  function send(type, mux, text) {
    const bytes = typeof text === 'string' ? encoder.encode(text) : text;
    if (bytes.length === 0) return frame(type, mux, bytes);
    for (let at = 0; at < bytes.length; at += CHUNK) frame(type, mux, bytes.subarray(at, at + CHUNK));
  }

  function writeFile(path, text) {
    const name = encoder.encode(path);
    const body = encoder.encode(text);
    const payload = new Uint8Array(name.length + 1 + body.length);
    payload.set(name, 0);
    payload.set(body, name.length + 1);
    frame('W', 0, payload);
  }

  function goLive() {
    if (live) return;
    live = true;
    frame('T', 0, encoder.encode(String(Math.floor(Date.now() / 1000))));
    frame('E', 0, crypto.getRandomValues(new Uint8Array(64)));
    for (const out of waiting.splice(0)) emulator.bus.send('virtio-console0-input-bytes', out);
  }

  function received(bytes) {
    const joined = new Uint8Array(inbox.length + bytes.length);
    joined.set(inbox, 0);
    joined.set(bytes, inbox.length);
    let at = 0;
    while (joined.length - at >= 4) {
      const size = joined[at + 2] | (joined[at + 3] << 8);
      if (joined.length - at < 4 + size) break;
      const type = String.fromCharCode(joined[at]);
      const mux = joined[at + 1];
      const payload = joined.slice(at + 4, at + 4 + size);
      at += 4 + size;
      if (type === 'H') goLive();
      else if (type === 'D') byMux.get(mux)?.write(payload);
      else if (type === 'X') byMux.get(mux)?.end();
    }
    inbox = joined.slice(at);
  }

  function boot() {
    if (booting) return booting;
    booting = (async () => {
      const { V86 } = await import(new URL('libv86.mjs', BASE).href);
      emulator = new V86({
        wasm_path: new URL('v86.wasm', BASE).href,
        bios: { url: new URL('seabios.bin', BASE).href },
        vga_bios: { url: new URL('vgabios.bin', BASE).href },
        bzimage: { url: new URL('bzImage', BASE).href },
        cmdline: 'console=ttyS0 quiet loglevel=3 tsc=reliable mitigations=off random.trust_cpu=on',
        memory_size: MEMORY,
        vga_memory_size: 2 << 20,
        autostart: true,
        disable_keyboard: true,
        disable_mouse: true,
        disable_speaker: true,
        virtio_console: true,
      });
      emulator.add_listener('virtio-console0-output-bytes', received);
      const late = setTimeout(() => {
        if (!live) for (const session of sessions.values()) session.term.write("\r\n\x1b[31m Linux didn't start in time.\x1b[0m Reload the page to try again.\r\n");
      }, 45000);
      const started = new Promise((resolve) => { const check = setInterval(() => { if (live) { clearInterval(check); resolve(); } }, 200); });
      await started;
      clearTimeout(late);
    })();
    booting.catch((error) => {
      booting = null;
      for (const session of sessions.values()) session.term.write(`\r\n\x1b[31mLinux didn't start: ${error.message}\x1b[0m\r\n`);
    });
    return booting;
  }

  function freeMux() {
    for (let mux = 1; mux < 64; mux++) if (!byMux.has(mux)) return mux;
    return -1;
  }

  function hookCall(data) {
    const split = data.indexOf(';');
    const method = split < 0 ? data : data.slice(0, split);
    let args = {};
    try { args = JSON.parse(split < 0 ? '{}' : data.slice(split + 1) || '{}'); } catch { args = {}; }
    if (/^(settings|store)\.open$|^theme\.set$|^spawn\.open$/.test(method)) host?.call(method, args);
    return true;
  }

  function colourCode(cell, side) {
    if (side === 'fg') return cell.isFgDefault() ? -1 : cell.isFgRGB() ? 0x1000000 | cell.getFgColor() : cell.getFgColor();
    return cell.isBgDefault() ? -1 : cell.isBgRGB() ? 0x1000000 | cell.getBgColor() : cell.getBgColor();
  }

  function runsOf(line, cols, cell) {
    const runs = [];
    let run = null;
    for (let x = 0; x < cols; x++) {
      line.getCell(x, cell);
      const width = cell.getWidth();
      if (width === 0) continue;
      let text = cell.getChars() || ' ';
      if (width === 2 && text.length === 1) text += '⁠';
      const fg = colourCode(cell, 'fg');
      const bg = colourCode(cell, 'bg');
      const flags = (cell.isBold() ? 1 : 0) | (cell.isItalic() ? 2 : 0) | (cell.isUnderline() ? 4 : 0) | (cell.isInverse() ? 8 : 0)
        | (cell.isDim() ? 16 : 0) | (cell.isInvisible() ? 32 : 0) | (cell.isStrikethrough() ? 64 : 0);
      if (run && run[1] === fg && run[2] === bg && run[3] === flags) run[0] += text;
      else runs.push(run = [text, fg, bg, flags]);
    }
    const last = runs[runs.length - 1];
    if (last && last[2] === -1 && !(last[3] & 8)) {
      last[0] = last[0].replace(/ +$/, '');
      if (!last[0]) runs.pop();
    }
    return runs;
  }

  class Session {
    constructor(id, cols, rows, Terminal) {
      this.id = id;
      this.mux = freeMux();
      this.cache = [];
      this.queued = false;
      this.fresh = true;
      this.term = new Terminal({ cols, rows, scrollback: 2000, allowProposedApi: true, convertEol: false });
      this.term.parser.registerOscHandler(7701, hookCall);
      this.term.onData((data) => send('D', this.mux, data));
      this.term.onWriteParsed(() => this.schedule());
      byMux.set(this.mux, this);
      this.term.write('\x1b[2m Starting Linux…\x1b[0m');
    }
    start() {
      const schemes = host?.schemes?.() ?? { ids: [], current: '' };
      writeFile('/run/mars/schemes', schemes.ids.join('\n') + '\n');
      writeFile('/run/mars/scheme', schemes.current + '\n');
      send('O', this.mux, `${this.term.cols} ${this.term.rows}`);
    }
    write(bytes) {
      if (this.fresh) {
        this.fresh = false;
        this.term.reset();
      }
      this.term.write(bytes);
    }
    end() {
      sizes.delete(this.id);
      byMux.delete(this.mux);
      sessions.delete(this.id);
      this.term.dispose();
      host?.qt?.marsTermEnded(this.id);
    }
    schedule() {
      if (this.queued) return;
      this.queued = true;
      requestAnimationFrame(() => { this.queued = false; this.render(); });
    }
    render() {
      if (!host?.qt) return;
      const buffer = this.term.buffer.active;
      const top = buffer.viewportY;
      const cell = buffer.getNullCell();
      const rows = {};
      for (let y = 0; y < this.term.rows; y++) {
        const line = buffer.getLine(top + y);
        const runs = line ? runsOf(line, this.term.cols, cell) : [];
        const key = JSON.stringify(runs);
        if (this.cache[y] !== key) {
          this.cache[y] = key;
          rows[y] = runs;
        }
      }
      const cursorY = buffer.baseY + buffer.cursorY - top;
      const hidden = this.term._core?.coreService?.isCursorHidden ?? false;
      const shown = !hidden && !this.fresh && cursorY >= 0 && cursorY < this.term.rows;
      host.qt.marsTermFrame(this.id, JSON.stringify({ n: this.term.rows, r: rows, c: [buffer.cursorX, cursorY, shown] }));
    }
  }

  const KEYS = { Up: 'A', Down: 'B', Right: 'C', Left: 'D', Home: 'H', End: 'F' };
  const TILDE = { PageUp: 5, PageDown: 6, Insert: 2, Delete: 3, F5: 15, F6: 17, F7: 18, F8: 19, F9: 20, F10: 21, F11: 23, F12: 24 };
  const SS3 = { F1: 'P', F2: 'Q', F3: 'R', F4: 'S' };

  function sequence(session, name, mods) {
    const mod = mods ? `;${1 + (mods & 1 ? 1 : 0) + (mods & 2 ? 2 : 0) + (mods & 4 ? 4 : 0)}` : '';
    const appCursor = session.term.modes.applicationCursorKeysMode;
    if (KEYS[name]) return mod ? `\x1b[1${mod}${KEYS[name]}` : `${appCursor ? '\x1bO' : '\x1b['}${KEYS[name]}`;
    if (TILDE[name]) return `\x1b[${TILDE[name]}${mod}~`;
    if (SS3[name]) return mod ? `\x1b[1${mod}${SS3[name]}` : `\x1bO${SS3[name]}`;
    switch (name) {
      case 'Backspace': return mods & 4 ? '\x08' : mods & 2 ? '\x1b\x7f' : '\x7f';
      case 'Tab': return '\t';
      case 'Backtab': return '\x1b[Z';
      case 'Enter': return mods & 2 ? '\x1b\r' : '\r';
      case 'Escape': return '\x1b';
      default: return '';
    }
  }

  let Terminal = null;
  const terminalLib = () => Terminal ? Promise.resolve(Terminal)
    : import(new URL('xterm-headless.mjs', BASE).href).then((m) => (Terminal = m.Terminal));

  globalThis.marsTerm = {
    attach(api) { host = api; },
    prefetch() {
      terminalLib().catch(() => {});
      boot();
    },
    async open(id, cols, rows) {
      sizes.set(id, sizes.get(id) ?? [cols, rows]);
      const Lib = await terminalLib();
      if (!sizes.has(id)) return;
      const [wantCols, wantRows] = sizes.get(id);
      const session = new Session(id, wantCols, wantRows, Lib);
      sessions.set(id, session);
      session.render();
      boot();
      session.start();
    },
    close(id) {
      sizes.delete(id);
      const session = sessions.get(id);
      if (!session) return;
      send('K', session.mux, '');
      byMux.delete(session.mux);
      sessions.delete(id);
      session.term.dispose();
    },
    resize(id, cols, rows) {
      sizes.set(id, [cols, rows]);
      const session = sessions.get(id);
      if (!session || (session.term.cols === cols && session.term.rows === rows)) return;
      session.term.resize(cols, rows);
      session.cache = [];
      send('R', session.mux, `${cols} ${rows}`);
      session.render();
    },
    key(id, name, mods, text) {
      const session = sessions.get(id);
      if (!session) return;
      const data = name ? sequence(session, name, mods) : text;
      if (!data) return;
      session.term.scrollToBottom();
      send('D', session.mux, data);
    },
    wheel(id, steps) {
      const session = sessions.get(id);
      if (!session) return;
      if (session.term.buffer.active.type === 'alternate') {
        const arrow = sequence(session, steps < 0 ? 'Up' : 'Down', 0);
        send('D', session.mux, arrow.repeat(Math.min(Math.abs(steps), 10)));
        return;
      }
      session.term.scrollLines(steps);
      session.render();
    },
    paste(id) {
      const session = sessions.get(id);
      navigator.clipboard?.readText().then((text) => {
        if (!session || !text) return;
        let data = text.replace(/\r?\n/g, '\r');
        if (session.term.modes.bracketedPasteMode) data = `\x1b[200~${data}\x1b[201~`;
        send('D', session.mux, data);
      }).catch(() => {});
    },
  };
})();
