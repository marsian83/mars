#!/bin/sh
set -e
W=$(cd "$(dirname "$0")" && pwd)
PAGE=${PAGE:-$W/page}
BUILD=${BUILD:-$W/build}
OUT=${OUT:-$W/../../packages/web/public/try}

mkdir -p "$OUT/fonts" "$OUT/fs/demo"
cp "$PAGE/index.html" "$PAGE/demo-core.js" "$PAGE/vm-term.js" "$PAGE/pictures-worker.js" "$PAGE/demo-data.json" "$PAGE/demo-store.json" "$PAGE/demo-walls.json" "$PAGE/preload.json" "$OUT/"
cp "$BUILD/mars-ui.js" "$BUILD/qtloader.js" "$OUT/"
split -n 2 -d -a 1 --additional-suffix=.wasm "$BUILD/mars-ui.wasm" "$OUT/mars-ui."
cp "$PAGE/fonts/"*.otf "$OUT/fonts/"
rsync -a --delete --delete-excluded --exclude walls "$PAGE/fs/demo/" "$OUT/fs/demo/"
mkdir -p "$OUT/vm"
rsync -a --delete "$PAGE/vm/" "$OUT/vm/"

bytes=$(stat -c %s "$BUILD/mars-ui.wasm")
sed -i "s/const WASM_BYTES = [0-9]*;/const WASM_BYTES = $bytes;/" "$OUT/index.html"

du -sh "$OUT"
ls -la "$OUT"/mars-ui.*
