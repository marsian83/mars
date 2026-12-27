#!/bin/bash
# Intel's camera stack for the IPU7 (Lunar Lake): the closed tuning libraries, the camera HAL
# and its GStreamer source, built from the commits below into ~/.local/opt/mars-camera. No
# root: root/apply.sh copies the folder to /usr/lib/mars-camera/intel at its next run, where
# mars-camera.service runs it, so it is built for that place (the paths the HAL and its
# GStreamer source keep inside them) and only put here. setup.sh runs it detached on machines
# with an IPU7; a few minutes the first time, nothing when the commits and this script are
# unchanged. Failures come as a notification; everything is logged to
# ~/.cache/mars/camera-install.log.
set -uo pipefail
here=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
cache=${XDG_CACHE_HOME:-$HOME/.cache}/mars
prefix=$HOME/.local/opt/mars-camera
work=$cache/camera-src
dest=/usr/lib/mars-camera/intel
stage=$work/stage
root=$stage$dest

bins=(https://github.com/intel/ipu7-camera-bins 0525cdfb501b56dcffbacd4e46a13c63ab0f2866)
hal=(https://github.com/intel/ipu7-camera-hal 30ad691a040142e362e5ea0158460366386b9465)
src=(https://github.com/intel/icamerasrc 7517af78f49a18dde6de86042055aa14ebe6d184)

mkdir -p "$cache"
exec 9>"$cache/camera-install.lock"
flock -n 9 || exit 0
[ -t 1 ] || exec >"$cache/camera-install.log" 2>&1

fail() {
  echo "$1"
  notify-send -a Camera -h boolean:x-mars-own:true -u critical "Camera: $1" "See ~/.cache/mars/camera-install.log"
  exit 1
}

want=$(cat "$0" | sha1sum)
[ "$(cat "$prefix/.built" 2>/dev/null)" = "$want" ] && exit 0

checkout() { # checkout DIR URL COMMIT
  local dir=$work/$1
  if [ "$(git -C "$dir" rev-parse HEAD 2>/dev/null)" != "$3" ]; then
    rm -rf "$dir"
    git init -q "$dir" &&
      git -C "$dir" fetch -q --depth 1 "$2" "$3" &&
      git -C "$dir" checkout -q FETCH_HEAD || fail "couldn't fetch $2"
  fi
  git -C "$dir" clean -qfdx
  git -C "$dir" checkout -q -- .
}

checkout bins "${bins[@]}"
checkout hal "${hal[@]}"
checkout src "${src[@]}"

# Built for $dest, installed under $stage (DESTDIR); the .pc files point at the staged copy
# while the build reads them
rm -rf "$stage"
mkdir -p "$root/lib" "$root/include"
cp -rT "$work/bins/lib" "$root/lib"
cp -rT "$work/bins/include" "$root/include"
rm -rf "$root/lib/firmware"
staged_pc() { sed -i "s|^prefix=.*|prefix=$root|" "$root"/lib/pkgconfig/*.pc; }
staged_pc
export PKG_CONFIG_PATH=$root/lib/pkgconfig

# Arch's jsoncpp headers live in json/, the HAL asks for jsoncpp/json/; and its install
# puts sensor images in /boot, which the IPU7 doesn't use
mkdir -p "$work/compat/jsoncpp"
ln -sfn /usr/include/json "$work/compat/jsoncpp/json"
sed -i '/DESTINATION \/boot/d' "$work/hal/CMakeLists.txt"
# it keeps what 3A learned about the room between starts in /run/camera, which nothing creates:
# the service's state folder instead (StateDirectory= in mars-camera.service)
sed -i 's|"/run/camera/"|"/var/lib/mars-camera/hal/"|' "$work/hal/src/platformdata/PlatformData.h"
cmake -S "$work/hal" -B "$work/hal/build" \
  -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
  -DCMAKE_INSTALL_PREFIX="$dest" \
  -DCMAKE_INSTALL_LIBDIR=lib \
  -DCMAKE_CXX_FLAGS="-I$work/compat" \
  -DIPU_VERSIONS=ipu7x \
  -DBUILD_CAMHAL_ADAPTOR=ON \
  -DBUILD_CAMHAL_PLUGIN=ON \
  -DUSE_STATIC_GRAPH=ON \
  -DUSE_STATIC_GRAPH_AUTOGEN=ON || fail "couldn't configure the camera HAL"
nice -n 15 make -s -C "$work/hal/build" -j"$(nproc)" || fail "couldn't build the camera HAL"
make -s -C "$work/hal/build" install DESTDIR="$stage" >/dev/null || fail "couldn't install the camera HAL"
staged_pc

cd "$work/src" || fail "no icamerasrc checkout"
./autogen.sh >/dev/null 2>&1 || true
CHROME_SLIM_CAMHAL=ON ./configure -q --prefix="$dest" DEFAULT_CAMERA=0 CPPFLAGS="-I$root/include" ||
  fail "couldn't configure icamerasrc"
nice -n 15 make -s -j"$(nproc)" || fail "couldn't build icamerasrc"
make -s install DESTDIR="$stage" >/dev/null || fail "couldn't install icamerasrc"

# Only what runs: headers, .pc files and libtool's archives stay behind. .built is written last
# and the folder moves into place whole, so apply.sh never copies a half-built one.
rm -rf "$root/include" "$root/lib/pkgconfig"
find "$root" \( -name '*.la' -o -name '*.a' \) -delete
echo "$want" >"$root/.built"
rm -rf "$prefix"
mkdir -p "${prefix%/*}"
mv "$root" "$prefix" || fail "couldn't move the build to $prefix"
rm -rf "$stage"
exit 0
