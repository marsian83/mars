(() => {
  const BASE = new URL('vm/', location.href);
  const MEMORY = 96 << 20;
  const CHUNK = 60000;
  const PIECE = 1024;
  const FULL_WAIT_MS = 10;
  const FULL_WAIT_MOST_MS = 500;
  const WARM_SESSION = 63;
  const encoder = new TextEncoder();

  let host = null;
  let emulator = null;
  let booting = null;
  let live = false;
  let warm = true;
  let inbox = new Uint8Array(0);
  let fullWait = 0;
  let fullWaitMs = FULL_WAIT_MS;
  const outbox = [];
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
    outbox.push(out);
    if (live) deliver();
  }

  function deliver() {
    clearTimeout(fullWait);
    const input = emulator.v86.cpu.devices.virtio_console.virtio.queues[0];
    while (outbox.length > 0) {
      if (!input.has_request()) {
        fullWait = setTimeout(deliver, fullWaitMs);
        fullWaitMs = Math.min(fullWaitMs * 2, FULL_WAIT_MOST_MS);
        return;
      }
      fullWaitMs = FULL_WAIT_MS;
      const [out] = outbox;
      emulator.bus.send('virtio-console0-input-bytes', out.subarray(0, PIECE));
      if (out.length > PIECE) outbox[0] = out.subarray(PIECE);
      else outbox.shift();
    }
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
    const held = outbox.splice(0);
    live = true;
    frame('T', 0, encoder.encode(String(Math.floor(Date.now() / 1000))));
    frame('E', 0, crypto.getRandomValues(new Uint8Array(64)));
    outbox.push(...held);
    deliver();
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
      if (type === 'D') byMux.get(mux)?.write(payload);
      else if (type === 'X') byMux.get(mux)?.end();
    }
    inbox = joined.slice(at);
  }

  async function snapshot() {
    const response = await fetch(new URL('state.bin.gz', BASE));
    if (!response.ok) throw new Error(`state.bin.gz: ${response.status}`);
    return new Response(response.body.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer();
  }

  function boot() {
    if (booting) return booting;
    booting = (async () => {
      const { V86 } = await import(new URL('libv86.mjs', BASE).href);
      const state = await snapshot();
      emulator = new V86({
        wasm_path: new URL('v86.wasm', BASE).href,
        initial_state: { buffer: state },
        memory_size: MEMORY,
        vga_memory_size: 2 << 20,
        autostart: true,
        disable_keyboard: true,
        disable_mouse: true,
        disable_speaker: true,
        virtio_console: true,
      });
      emulator.add_listener('virtio-console0-output-bytes', received);
      emulator.add_listener('emulator-started', goLive);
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
    if (/^(settings|store)\.open$|^demo\.pacman$|^theme\.set$|^spawn\.open$/.test(method)) host?.call(method, args);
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
      this.warm = warm && !globalThis.marsVmBoot;
      if (this.warm) warm = false;
      this.mux = this.warm ? WARM_SESSION : freeMux();
      this.cache = [];
      this.queued = false;
      this.fresh = true;
      this.term = new Terminal({ cols, rows, scrollback: 2000, allowProposedApi: true, convertEol: false });
      this.term.parser.registerOscHandler(7701, hookCall);
      this.term.onData((data) => this.input(data));
      this.term.onWriteParsed(() => this.schedule());
      byMux.set(this.mux, this);
      this.term.write('\x1b[2m Starting Linux…\x1b[0m');
    }
    input(data) {
      if (globalThis.marsVmBoot) this.pty?.write(data);
      else send('D', this.mux, data);
    }
    sized(cols, rows) {
      if (globalThis.marsVmBoot) this.pty?.resize(cols, rows);
      else send('R', this.mux, `${cols} ${rows}`);
    }
    hangup() {
      if (globalThis.marsVmBoot) {
        this.pty?.close();
        byMux.delete(this.mux);
        return;
      }
      byMux.set(this.mux, { write() {}, end: () => byMux.delete(this.mux) });
      send('K', this.mux, '');
    }
    async startVm() {
      const vm = await globalThis.marsVmBoot;
      if (!sessions.has(this.id)) return;
      this.pty = await vm.spawn(undefined, [], { cols: this.term.cols, rows: this.term.rows, user: 'user' });
      const reader = this.pty.output.getReader();
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        this.write(value);
      }
      if (sessions.has(this.id)) this.end();
    }
    start() {
      if (globalThis.marsVmBoot) {
        this.startVm().catch((e) => { this.write(`\r\n${e.message}\r\n`); });
        return;
      }
      const schemes = host?.schemes?.() ?? { ids: [], current: '' };
      writeFile('/run/mars/schemes', schemes.ids.join('\n') + '\n');
      writeFile('/run/mars/scheme', schemes.current + '\n');
      const size = `${this.term.cols} ${this.term.rows}`;
      if (!this.warm) return send('O', this.mux, size);
      send('R', this.mux, size);
      send('D', this.mux, '\x0c');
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
      if (!globalThis.marsVmBoot) boot();
    },
    async open(id, cols, rows) {
      sizes.set(id, sizes.get(id) ?? [cols, rows]);
      const Lib = await terminalLib();
      if (!sizes.has(id)) return;
      const [wantCols, wantRows] = sizes.get(id);
      const session = new Session(id, wantCols, wantRows, Lib);
      sessions.set(id, session);
      session.render();
      if (!globalThis.marsVmBoot) boot();
      session.start();
    },
    close(id) {
      sizes.delete(id);
      const session = sessions.get(id);
      if (!session) return;
      session.hangup();
      sessions.delete(id);
      session.term.dispose();
    },
    resize(id, cols, rows) {
      sizes.set(id, [cols, rows]);
      const session = sessions.get(id);
      if (!session || (session.term.cols === cols && session.term.rows === rows)) return;
      session.term.resize(cols, rows);
      session.cache = [];
      session.sized(cols, rows);
      session.render();
    },
    key(id, name, mods, text) {
      const session = sessions.get(id);
      if (!session) return;
      const data = name ? sequence(session, name, mods) : text;
      if (!data) return;
      session.term.scrollToBottom();
      session.input(data);
    },
    wheel(id, steps) {
      const session = sessions.get(id);
      if (!session) return;
      if (session.term.buffer.active.type === 'alternate') {
        const arrow = sequence(session, steps < 0 ? 'Up' : 'Down', 0);
        session.input(arrow.repeat(Math.min(Math.abs(steps), 10)));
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
        session.input(data);
      }).catch(() => {});
    },
  };
})();
