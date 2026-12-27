#!/bin/bash
# mars-link's build in dev mode (a package runs `make install` itself), into MARS_PREFIX (the dev
# prefix); setup.sh runs it detached, as the first one compiles ~200 crates (a few
# minutes, build tree in ~/.cache/mars/link-target). After that it's seconds when the source
# changed and nothing when it didn't. Then the daemon runs (mars-link.service), on the new
# binary when there is one. Failures come as a notification; everything is logged to
# ~/.cache/mars/link-install.log.
set -uo pipefail
here=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
cache=${XDG_CACHE_HOME:-$HOME/.cache}/mars
prefix=${MARS_PREFIX:-/usr}
bin=$prefix/lib/mars/libexec/mars-link
mkdir -p "$cache"
exec 9>"$cache/link-install.lock"
flock -n 9 || exit 0 # one at a time; the one running finishes the job
exec >"$cache/link-install.log" 2>&1

fail() {
  echo "$1"
  notify-send -a "Phones and tablets" -h boolean:x-mars-own:true -u critical "mars-link: $1" "See ~/.cache/mars/link-install.log"
  exit 1
}

# The app: the daemon's setup network serves this copy to phones that don't have it yet, and
# pushes it to linked phones running an older build (it reads the .version file on each link).
# Both are committed in app/ (app/build.sh makes them); without them, setup says the app isn't here.
make -s -C "$here" install-app PREFIX="$prefix" || fail "couldn't install the app"

# Built already from exactly this source? Then it only has to be running.
want=$(cd "$here" && find Cargo.toml Cargo.lock Makefile proto core files pointer bluetooth display audio daemon ../mars-shell/core/proto -type f -print0 |
  LC_ALL=C sort -z | xargs -0 sha1sum | sha1sum)
if [ -x "$bin" ] && [ "$(cat "$cache/link.stamp" 2>/dev/null)" = "$want" ]; then
  feature_off devices 2>/dev/null || systemctl --user enable --now mars-link.service
  exit 0
fi

command -v cargo >/dev/null || fail "needs Rust (cargo) to build"
if [ ! -x "$bin" ] && [ "$(df --output=avail -BM "$cache" | tail -1 | tr -dc 0-9)" -lt 1500 ]; then
  fail "needs about 1.5 GB free to build"
fi
# quietly: it shares the machine with whatever you're doing
nice -n 15 make -s -C "$here" install PREFIX="$prefix" || fail "couldn't build"
echo "$want" >"$cache/link.stamp"

# the running daemon holds the binary it started from
systemctl --user daemon-reload
feature_off devices 2>/dev/null && exit 0
systemctl --user enable mars-link.service
systemctl --user restart mars-link.service
exit 0
