import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import zlib from 'node:zlib';

const FAKE_XTERM = `export class Terminal {
  constructor() {
    this.modes = {};
    this.parser = { registerOscHandler() {} };
    this.buffer = { active: { viewportY: 0, baseY: 0, cursorX: 0, cursorY: 0, getNullCell() {}, getLine() {} } };
  }
  onData() {}
  onWriteParsed() {}
  write() {}
  reset() {}
  dispose() {}
  scrollToBottom() {}
}`;

const FAKE_V86 = `const BUFFERS = 16;
const BUFFER_BYTES = 4096;
export class V86 {
  constructor() {
    globalThis.machine = this;
    this.listeners = {};
    this.buffers = [];
    this.held = new Uint8Array(0);
    this.open = new Map();
    this.bus = { send: (name, bytes) => this.sent(bytes) };
    this.stuck = false;
    this.asked = 0;
    const input = { has_request: () => {
      this.asked += 1;
      return !this.stuck && this.buffers.length < BUFFERS;
    } };
    this.v86 = { cpu: { devices: { virtio_console: { virtio: { queues: [input] } } } } };
    setTimeout(() => this.listeners['emulator-started'](), 50);
  }
  add_listener(name, listener) { this.listeners[name] = listener; }
  sent(bytes) {
    if (this.buffers.length === BUFFERS) return;
    this.buffers.push(bytes.slice(0, BUFFER_BYTES));
    if (this.buffers.length === 1) setTimeout(() => this.read(), 0);
  }
  read() {
    this.held = Buffer.concat([this.held, ...this.buffers.splice(0)]);
    while (this.held.length >= 4) {
      const size = this.held[2] | (this.held[3] << 8);
      if (this.held.length < 4 + size) return;
      this.handle(String.fromCharCode(this.held[0]), this.held[1], this.held.subarray(4, 4 + size));
      this.held = this.held.subarray(4 + size);
    }
  }
  handle(type, mux, payload) {
    if (type === 'O' && !this.open.has(mux)) this.open.set(mux, '');
    if (type === 'D' && this.open.has(mux)) this.open.set(mux, this.open.get(mux) + Buffer.from(payload));
    if (type === 'K' && this.open.delete(mux)) this.listeners['virtio-console0-output-bytes'](Uint8Array.of('X'.charCodeAt(0), mux, 0, 0));
  }
}`;

const page = fs.mkdtempSync(path.join(os.tmpdir(), 'mars-web-terminal-'));
after(() => fs.rmSync(page, { recursive: true }));
fs.mkdirSync(path.join(page, 'vm'));
fs.writeFileSync(path.join(page, 'vm', 'libv86.mjs'), FAKE_V86);
fs.writeFileSync(path.join(page, 'vm', 'xterm-headless.mjs'), FAKE_XTERM);
globalThis.location = { href: `${pathToFileURL(page)}/` };
globalThis.fetch = async () => new Response(zlib.gzipSync('state'));
await import('../page/vm-term.js');

const ended = [];
globalThis.marsTerm.attach({ qt: { marsTermFrame() {}, marsTermEnded: (id) => ended.push(id) } });

async function until(what) {
  for (let step = 0; step < 300 && !what(); step++) await sleep(10);
}

test('a terminal opened in place of a closed one stays open while Linux starts', async () => {
  await globalThis.marsTerm.open('first', 80, 24);
  await globalThis.marsTerm.open('second', 80, 24);
  globalThis.marsTerm.close('second');
  await globalThis.marsTerm.open('third', 80, 24);
  globalThis.marsTerm.key('third', '', 0, 'typed in the third');
  const heard = () => [...(globalThis.machine?.open.values() ?? [])].includes('typed in the third');
  await until(heard);
  assert.ok(heard());
  assert.deepEqual(ended, []);
});

test('a large paste arrives whole, and what is typed after it too', async () => {
  const pasted = 'mars '.repeat(24000);
  Object.defineProperty(globalThis, 'navigator', { value: { clipboard: { readText: async () => pasted } }, configurable: true });
  await globalThis.marsTerm.open('paste', 80, 24);
  globalThis.marsTerm.paste('paste');
  await sleep(0);
  globalThis.marsTerm.key('paste', '', 0, 'typed after');
  const whole = () => [...globalThis.machine.open.values()].includes(`${pasted}typed after`);
  await until(whole);
  assert.ok(whole());
});

test('a Linux that takes nothing is asked less and less often, and gets what was typed once it does', async () => {
  await globalThis.marsTerm.open('stuck', 80, 24);
  const { machine } = globalThis;
  machine.stuck = true;
  machine.asked = 0;
  globalThis.marsTerm.key('stuck', '', 0, 'typed meanwhile');
  await sleep(600);
  assert.ok(machine.asked < 10, `asked ${machine.asked} times`);
  machine.stuck = false;
  const heard = () => [...machine.open.values()].includes('typed meanwhile');
  await until(heard);
  assert.ok(heard());
});
