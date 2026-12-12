#!/bin/sh
set -eu
W=$(cd "$(dirname "$0")" && pwd)
SRC=${SRC:-$(cd "$W/../../../.." && pwd)}
BR=${BR:?set BR to an unpacked Buildroot 2026.11}
OUT=${OUT:-$W/out}
T=$W/tree
staged=$T/board/staged
mkdir -p "$staged/etc/xdg/fastfetch" "$staged/usr/share/fastfetch/logos"
cp "$SRC/root/etc/os-release" "$staged/etc/os-release"
python3 - "$SRC/root/etc/xdg/fastfetch/config.jsonc" "$staged/etc/xdg/fastfetch/config.jsonc" <<'PY'
import json, sys
config = json.load(open(sys.argv[1]))
config.setdefault("modules", ["title", "separator", "os", "kernel", "uptime", "shell", "terminal", "cpu", "memory", "disk", "locale", "break", "colors"])
json.dump(config, open(sys.argv[2], "w"), indent=2)
PY
sed -e 's/\$1/\x1b[38;2;244;122;77m/g' -e 's/\$2/\x1b[38;2;185;52;27m/g' \
    "$SRC/mars/.local/share/mars/brand/mars-mark.txt" > "$staged/usr/share/fastfetch/logos/mars"
(
    cd "$T/board/overlay"
    find home/visitor -type d | while read -r dir; do echo "/$dir d 755 1000 1000 - - - - -"; done
    find home/visitor -type f | while read -r file; do echo "/$file f 644 1000 1000 - - - - -"; done
) > "$T/board/staged.permissions"
make -C "$BR" O="$OUT" BR2_EXTERNAL="$T" mars_web_defconfig
make -C "$BR" O="$OUT"
ls -la "$OUT/images"
PAGE=${PAGE:-$W/../page}
node "$W/boot-check.mjs" "$OUT/images/bzImage" "$PAGE"
cp "$OUT/images/bzImage" "$PAGE/vm/bzImage"
ls -la "$PAGE/vm/bzImage"
