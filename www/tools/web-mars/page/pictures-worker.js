const SIGMA = 42 / 255;
const NEAREST_BOOST = 0.6;
const LUMA_KEPT = 0.55;
const RW = 0.299, GW = 0.587, BW = 0.114;
const DISTANCE_SCALE = 3;
const STEPS = 64;

const tables = new Map();

function hex(text) {
  const h = text.replace('#', '');
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
}

function mappedTable(palette) {
  const key = palette.join(',');
  if (tables.has(key)) return tables.get(key);
  const colours = palette.map(hex);
  const table = new Float32Array(STEPS * STEPS * STEPS * 3);
  const twoSigma2 = 2 * SIGMA * SIGMA;
  let at = 0;
  for (let ri = 0; ri < STEPS; ri++) {
    const r = ri / (STEPS - 1);
    for (let gi = 0; gi < STEPS; gi++) {
      const g = gi / (STEPS - 1);
      for (let bi = 0; bi < STEPS; bi++) {
        const b = bi / (STEPS - 1);
        let nearest = 0, nearestD = Infinity, sum = 0, mr = 0, mg = 0, mb = 0;
        for (let i = 0; i < colours.length; i++) {
          const c = colours[i];
          const dr = r - c[0], dg = g - c[1], db = b - c[2];
          const d = DISTANCE_SCALE * (RW * dr * dr + GW * dg * dg + BW * db * db);
          if (d < nearestD) { nearestD = d; nearest = i; }
          const w = Math.exp(-d / twoSigma2);
          sum += w; mr += w * c[0]; mg += w * c[1]; mb += w * c[2];
        }
        const n = colours[nearest];
        if (sum <= 0) {
          table[at++] = n[0]; table[at++] = n[1]; table[at++] = n[2];
        } else {
          const boost = NEAREST_BOOST * sum;
          const total = sum + boost;
          table[at++] = (mr + boost * n[0]) / total;
          table[at++] = (mg + boost * n[1]) / total;
          table[at++] = (mb + boost * n[2]) / total;
        }
      }
    }
  }
  tables.set(key, table);
  return table;
}

function recolourPixels(pixels, palette, strength) {
  const table = mappedTable(palette);
  const scale = (STEPS - 1) / 255;
  for (let i = 0; i < pixels.length; i += 4) {
    const R = pixels[i], G = pixels[i + 1], B = pixels[i + 2];
    const at = ((Math.round(R * scale) * STEPS + Math.round(G * scale)) * STEPS + Math.round(B * scale)) * 3;
    const r = R / 255, g = G / 255, b = B / 255;
    const mr = table[at], mg = table[at + 1], mb = table[at + 2];
    const kept = LUMA_KEPT * ((RW * r + GW * g + BW * b) - (RW * mr + GW * mg + BW * mb));
    const tr = mr + kept, tg = mg + kept, tb = mb + kept;
    const or = r + (tr - r) * strength, og = g + (tg - g) * strength, ob = b + (tb - b) * strength;
    pixels[i] = or <= 0 ? 0 : or >= 1 ? 255 : or * 255 + 0.5;
    pixels[i + 1] = og <= 0 ? 0 : og >= 1 ? 255 : og * 255 + 0.5;
    pixels[i + 2] = ob <= 0 ? 0 : ob >= 1 ? 255 : ob * 255 + 0.5;
  }
}

async function bitmapOf(source, longest) {
  const blob = source instanceof Blob ? source : await (await fetch(source)).blob();
  const full = await createImageBitmap(blob);
  if (!longest || Math.max(full.width, full.height) <= longest) return full;
  const scale = longest / Math.max(full.width, full.height);
  const small = await createImageBitmap(full, { resizeWidth: Math.round(full.width * scale), resizeHeight: Math.round(full.height * scale), resizeQuality: 'high' });
  full.close();
  return small;
}

async function encoded(canvas, quality) {
  const blob = await canvas.convertToBlob({ type: 'image/jpeg', quality });
  return new Uint8Array(await blob.arrayBuffer());
}

self.onmessage = async ({ data }) => {
  const { id, kind } = data;
  try {
    if (kind === 'recolour') {
      const bitmap = await bitmapOf(new Blob([data.bytes]), 3840);
      const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
      const ctx = canvas.getContext('2d', { willReadFrequently: true });
      ctx.drawImage(bitmap, 0, 0);
      bitmap.close();
      const image = ctx.getImageData(0, 0, canvas.width, canvas.height);
      recolourPixels(image.data, data.palette, data.strength);
      ctx.putImageData(image, 0, 0);
      const bytes = await encoded(canvas, 0.9);
      self.postMessage({ id, bytes }, [bytes.buffer]);
    } else if (kind === 'thumb') {
      const bitmap = await bitmapOf(data.url, 560);
      const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
      canvas.getContext('2d').drawImage(bitmap, 0, 0);
      bitmap.close();
      const bytes = await encoded(canvas, 0.82);
      self.postMessage({ id, bytes }, [bytes.buffer]);
    }
  } catch (error) {
    self.postMessage({ id, error: String(error) });
  }
};
