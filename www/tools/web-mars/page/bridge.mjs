import { createServer } from 'node:http';
import { connect } from 'node:net';
import { readFile, stat } from 'node:fs/promises';
import { appendFileSync } from 'node:fs';
import { extname, join, normalize } from 'node:path';
import { WebSocketServer } from 'ws';

const port = Number(process.env.PORT ?? 8091);
const socketPath = process.env.CORE_SOCKET ?? '/run/user/0/mars/core.sock';
const root = process.env.ROOT ?? new URL('.', import.meta.url).pathname;

const types = {
  '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript',
  '.wasm': 'application/wasm', '.css': 'text/css', '.svg': 'image/svg+xml',
  '.png': 'image/png', '.jpg': 'image/jpeg', '.json': 'application/json',
};

const record = process.env.RECORD;
const note = (d, l) => { if (record) appendFileSync(record, JSON.stringify({ d, t: Date.now(), l: l.trim() }) + '\n'); };
const fsRoots = (process.env.FS_ROOTS ?? '').split(':').filter(Boolean);

const server = createServer(async (req, res) => {
  const path = normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname));
  let file = join(root, path);
  const local = path.startsWith('/fs/') && await stat(join(root, path)).then(() => true, () => false);
  if (path.startsWith('/fs/') && !local) {
    file = path.slice(3);
    if (process.env.WEB_HOME && file.startsWith('/home/web_user/')) file = process.env.WEB_HOME + file.slice('/home/web_user'.length);
    if (!fsRoots.some((r) => file.startsWith(r + '/'))) {
      res.writeHead(403).end();
      return;
    }
  }
  try {
    if ((await stat(file)).isDirectory()) file = join(file, 'index.html');
    const body = await readFile(file);
    res.writeHead(200, {
      'content-type': types[extname(file)] ?? 'application/octet-stream',
      'cross-origin-opener-policy': 'same-origin',
      'cross-origin-embedder-policy': 'require-corp',
      'cross-origin-resource-policy': 'same-origin',
      'cache-control': 'no-store',
    });
    res.end(body);
  } catch {
    res.writeHead(404).end('not found');
  }
});

const wss = new WebSocketServer({ server, path: '/core' });
wss.on('connection', (ws) => {
  const core = connect(socketPath);
  let pending = '';
  core.setEncoding('utf8');
  core.on('data', (chunk) => {
    pending += chunk;
    let end;
    while ((end = pending.indexOf('\n')) >= 0) {
      note('in', pending.slice(0, end + 1));
      ws.send(pending.slice(0, end + 1));
      pending = pending.slice(end + 1);
    }
  });
  core.on('close', () => ws.close());
  core.on('error', () => ws.close());
  ws.on('message', (data) => { note('out', data.toString()); core.write(data.toString()); });
  ws.on('close', () => core.end());
});

server.listen(port, '0.0.0.0', () => console.log(`mars web on :${port}, core ${socketPath}`));
