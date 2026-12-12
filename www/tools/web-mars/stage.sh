#!/bin/sh
set -e
W=$(cd "$(dirname "$0")" && pwd)
SRC=${SRC:-$(cd "$W/../../.." && pwd)}
S="$W/stage"
mkdir -p "$S/stow/theme" "$S/stow/src/hypr/plugins" "$S/ui"
rsync -a --delete --exclude '*.qmlc' --exclude build "$SRC/src/mars-shell/ui/" "$S/ui.src/"
rsync -a "$SRC/theme/corners.toml" "$S/stow/theme/"
rsync -a --delete "$SRC/src/hypr/plugins/shared" "$S/stow/src/hypr/plugins/"
rm -rf "$S/merge" && mkdir -p "$S/merge"
cp -a "$S/ui.src/." "$S/merge/"
cp -a "$W/over/." "$S/merge/"
cp -a "$W/CMakeLists.txt" "$S/merge/CMakeLists.txt"
cp -a "$W/shim" "$S/merge/shim"
cp -a "$W/fonts" "$S/merge/webfonts"
cp -a "$W/qmlstubs" "$S/merge/qmlstubs"
cp -aL "$W/icons" "$S/merge/webicons"
rm -f "$S/merge/src/shell/wayland.cpp"
python3 "$W/reach.py" "$S/merge" "$S/merge/qml/settings/index.json" "$W/page/demo-core.js" > "$S/merge/dead.txt"
sed -i 's|Super+|Alt+|g' "$S/merge/qml/settings/look/BarPage.qml"
sed -i 's|return preview.showing ? "" : "Starting the camera…"|return preview.showing ? "" : "The camera stays off in a browser tab. On Mars this is a live preview."|' "$S/merge/qml/settings/devices/CameraPage.qml"
rsync -a --delete --checksum "$S/merge/" "$S/ui/"
