import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const [bzimage, page] = process.argv.slice(2);
const { V86 } = await import(pathToFileURL(path.join(page, 'vm', 'libv86.mjs')).href);
const read = (file) => {
  const bytes = fs.readFileSync(file);
  return { buffer: bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) };
};
const started = Date.now();
const emulator = new V86({
  wasm_path: path.join(page, 'vm', 'v86.wasm'),
  bios: read(path.join(page, 'vm', 'seabios.bin')),
  vga_bios: read(path.join(page, 'vm', 'vgabios.bin')),
  bzimage: read(bzimage),
  cmdline: process.env.CMDLINE ?? 'console=ttyS0 quiet loglevel=3 tsc=reliable mitigations=off random.trust_cpu=on',
  memory_size: 128 << 20,
  vga_memory_size: 2 << 20,
  autostart: true,
  disable_keyboard: true,
  disable_mouse: true,
  disable_speaker: true,
  virtio_console: true,
});
let serial = '';
emulator.add_listener('serial0-output-byte', (byte) => { serial += String.fromCharCode(byte); });
const timer = setTimeout(() => {
  console.error('no hello from mars-mux after 180 s; serial console:\n' + serial.slice(-4000));
  process.exit(1);
}, Number(process.env.WAIT ?? 180000));
let answered = false;
emulator.add_listener('virtio-console0-output-bytes', async (bytes) => {
  if (answered || bytes[0] !== 'H'.charCodeAt(0)) return;
  answered = true;
  console.log(`Linux is up, mars-mux answered after ${((Date.now() - started) / 1000).toFixed(1)} s`);
  clearTimeout(timer);
  emulator.destroy();
  process.exit(0);
});
