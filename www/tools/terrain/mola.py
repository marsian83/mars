import sys, json, math
import numpy as np
from PIL import Image
src, out = sys.argv[1], sys.argv[2]
ppd, top_lat, west = 64, 30.0, 180.0
rows = np.fromfile(src, dtype=">i2").reshape(-1, 11520).astype(np.float32)
clat, clon, half = 18.65, 226.2, 10.5
hl = half / math.cos(math.radians(clat))
r0, r1 = int((top_lat - (clat + half)) * ppd), int((top_lat - (clat - half)) * ppd)
c0, c1 = int((clon - hl - west) * ppd), int((clon + hl - west) * ppd)
crop = rows[r0:r1, c0:c1]
size = 512
img = Image.fromarray(crop, mode="F").resize((size, size), Image.BICUBIC)
a = np.asarray(img)
lo, hi = float(a.min()), float(a.max())
q = np.round((a - lo) / (hi - lo) * 65535).astype(np.uint32)
rgb = np.zeros((size, size, 3), np.uint8)
rgb[..., 0] = q >> 8; rgb[..., 1] = q & 255
Image.fromarray(rgb, "RGB").save(out)
print(json.dumps({"minMeters": round(lo), "maxMeters": round(hi), "spanKm": round(2*half*59.27)}))
prev = ((a - lo) / (hi - lo) * 255).astype(np.uint8)
Image.fromarray(prev).save(out.replace(".png", "-preview.png"))
