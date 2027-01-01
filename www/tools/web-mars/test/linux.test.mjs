import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';

const PAGE = new URL('../page/', import.meta.url);

const page = fs.mkdtempSync(path.join(os.tmpdir(), 'mars-web-linux-'));
after(() => fs.rmSync(page, { recursive: true }));
fs.mkdirSync(path.join(page, 'unkernel'));
fs.copyFileSync(new URL('linux.js', PAGE), path.join(page, 'linux.js'));
fs.writeFileSync(path.join(page, 'unkernel', 'web.mjs'), "export const createAudioOut = () => { throw new Error('the machine is made'); };");

function workerPage() {
  const heard = {};
  const container = new EventTarget();
  container.controller = null;
  const claim = async () => {
    container.controller = active;
    container.dispatchEvent(new Event('controllerchange'));
  };
  const active = { postMessage: (data) => setTimeout(() => heard.message?.({ data, waitUntil() {} }), 0) };
  const self = {
    addEventListener: (type, listener) => { heard[type] = listener; },
    location: { origin: 'https://example.com' }, registration: { scope: 'https://example.com/try/' }, clients: { claim },
  };
  new Function('self', fs.readFileSync(new URL('fs-sw.js', PAGE), 'utf8'))(self);
  container.register = async () => {};
  container.ready = Promise.resolve({ active });
  return container;
}

test('Linux starts on a page that a forced reload left without its worker', async () => {
  Object.defineProperty(globalThis, 'navigator', { value: { serviceWorker: workerPage() }, configurable: true });
  globalThis.fetch = async () => Response.json({ version: '0' });
  await import(pathToFileURL(path.join(page, 'linux.js')).href);
  const reached = globalThis.marsLinux.boot(new URLSearchParams(), {}).catch((error) => error.message);
  assert.equal(await Promise.race([reached, sleep(2000, 'still waiting', { ref: false })]), 'the machine is made');
});
