#!/bin/sh
set -e
W=$(cd "$(dirname "$0")" && pwd)
TC=${TC:?set TC to a folder holding emsdk/ and Qt/6.12.1}
. "$TC/emsdk/emsdk_env.sh" >/dev/null 2>&1
QT=$TC/Qt/6.12.1
"$W/stage.sh"
[ -f "$W/build/build.ninja" ] || sh "$QT/wasm_singlethread/bin/qt-cmake" -S "$W/stage/ui" -B "$W/build" -G Ninja \
    -DQT_HOST_PATH="$QT/gcc_64" -DCMAKE_BUILD_TYPE=Release >"$W/configure.log" 2>&1 || { tail -40 "$W/configure.log"; exit 1; }
cmake --build "$W/build" -j"${JOBS:-6}" -- -k 0 > "$W/build.log" 2>&1 || true
grep -E 'error:|FAILED' "$W/build.log" | head -60
tail -2 "$W/build.log"
