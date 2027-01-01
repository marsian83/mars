self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (event) => event.waitUntil(self.clients.claim()));
self.addEventListener('message', (event) => {
  if (event.data?.t === 'claim') event.waitUntil(self.clients.claim());
});
const scope = new URL(self.registration.scope).pathname;
const fsBase = `${scope}fs/`;
const imagePath = new RegExp(`^${scope}img/([0-9a-f]{16})/marsweb\\.erofs$`);
const kernelPath = new RegExp(`^${scope}img/([0-9a-f]{16})/unkernel\\.wasm$`);
const NETWORK_TURNS = 8;

self.addEventListener('fetch', (event) => {
  const url = new URL(event.request.url);
  if (url.origin !== self.location.origin) return;
  const image = imagePath.exec(url.pathname);
  if (image) return event.respondWith(serveImage(image[1], event.request));
  const kernel = kernelPath.exec(url.pathname);
  if (kernel) return event.respondWith(serveKernel(kernel[1], url.pathname));
  if (url.pathname.startsWith(fsBase)) event.respondWith(serveFile(event, url));
});

async function serveFile(event, url) {
  const client = (event.clientId && await self.clients.get(event.clientId))
    || (await self.clients.matchAll({ type: 'window' }))[0];
  if (!client) return fetch(event.request);
  const answer = await new Promise((resolve) => {
    const channel = new MessageChannel();
    channel.port1.onmessage = ({ data }) => resolve(data);
    client.postMessage({ t: 'fs', path: decodeURIComponent(url.pathname.slice(fsBase.length - 1)) }, [channel.port2]);
  });
  if (answer.miss) return fetch(event.request);
  if (!answer.bytes) return new Response('', { status: 404 });
  return new Response(answer.bytes, { headers: { 'Cross-Origin-Resource-Policy': 'same-origin' } });
}

async function serveKernel(version, path) {
  const cache = await caches.open(`mars-img-${version}`);
  const cached = await cache.match(path);
  if (cached) return cached;
  const response = await fetch(path);
  if (response.ok) await cache.put(path, response.clone());
  return response;
}

const images = new Map();

function openImage(version) {
  let image = images.get(version);
  if (image) return image;
  image = (async () => {
    const cache = await caches.open(`mars-img-${version}`);
    const key = `${scope}img/${version}/manifest.json`;
    let response = await cache.match(key);
    if (!response) {
      response = await fetch(key);
      if (!response.ok) throw new Error(`${key}: ${response.status}`);
      await cache.put(key, response.clone());
    }
    const manifest = await response.json();
    for (const name of await caches.keys()) {
      if (name.startsWith('mars-img-') && name !== `mars-img-${version}`) caches.delete(name);
    }
    const state = { version, cache, manifest, pieces: new Map(), queue: [], running: 0 };
    for (const piece of manifest.boot) loadPiece(state, piece);
    return state;
  })();
  images.set(version, image);
  image.catch(() => images.delete(version));
  return image;
}

function pieceUrl(state, piece) {
  return `${scope}img/${state.version}/${String(piece).padStart(4, '0')}.bin`;
}

function loadPiece(state, piece) {
  let pending = state.pieces.get(piece);
  if (pending) return pending;
  pending = (async () => {
    const url = pieceUrl(state, piece);
    const cached = await state.cache.match(url);
    if (cached) return new Uint8Array(await cached.arrayBuffer());
    await networkTurn(state);
    try {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`${url}: ${response.status}`);
      const bytes = new Uint8Array(await response.arrayBuffer());
      state.cache.put(url, new Response(bytes)).catch(() => {});
      return bytes;
    } finally {
      state.running--;
      state.queue.shift()?.();
    }
  })();
  state.pieces.set(piece, pending);
  pending.then(() => state.pieces.delete(piece), () => state.pieces.delete(piece));
  return pending;
}

function networkTurn(state) {
  if (state.running < NETWORK_TURNS) {
    state.running++;
    return Promise.resolve();
  }
  return new Promise((resolve) => state.queue.push(() => { state.running++; resolve(); }));
}

async function serveImage(version, request) {
  let state;
  try {
    state = await openImage(version);
  } catch (error) {
    return new Response(String(error), { status: 503 });
  }
  const { size, piece: PIECE } = state.manifest;
  const headers = {
    'Accept-Ranges': 'bytes',
    'Content-Type': 'application/octet-stream',
    'Cross-Origin-Resource-Policy': 'same-origin',
    ETag: `"${version}"`,
  };
  const asked = /^bytes=(\d*)-(\d*)$/.exec(request.headers.get('Range') ?? '');
  let start = 0;
  let end = size - 1;
  if (asked) {
    start = asked[1] ? Number(asked[1]) : Math.max(0, size - Number(asked[2]));
    end = asked[1] && asked[2] ? Math.min(Number(asked[2]), size - 1) : size - 1;
    if (start >= size || end < start) {
      return new Response('', { status: 416, headers: { ...headers, 'Content-Range': `bytes */${size}` } });
    }
    headers['Content-Range'] = `bytes ${start}-${end}/${size}`;
  }
  headers['Content-Length'] = String(end - start + 1);
  const status = asked ? 206 : 200;
  if (request.method === 'HEAD') return new Response(null, { status, headers });
  const first = Math.floor(start / PIECE);
  const last = Math.floor(end / PIECE);
  const loads = [];
  for (let p = first; p <= last; p++) loads.push(loadPiece(state, p));
  let next = 0;
  const body = new ReadableStream({
    async pull(controller) {
      try {
        const p = first + next;
        const bytes = await loads[next++];
        const from = p === first ? start - p * PIECE : 0;
        const to = p === last ? end - p * PIECE + 1 : bytes.length;
        controller.enqueue(bytes.subarray(from, to));
        if (p === last) controller.close();
      } catch (error) {
        controller.error(error);
      }
    },
  });
  return new Response(body, { status, headers });
}
