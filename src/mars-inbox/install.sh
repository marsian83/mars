#!/bin/bash
# mars-inbox's build in dev mode (a package runs `make install` itself), into MARS_PREFIX (the dev
# prefix); setup.sh runs it detached, as the first one compiles ~450 crates
# (several minutes, ~1.7 GB of build tree in ~/.cache/mars/inbox-target). After that it's
# seconds when the source changed and nothing when it didn't. Daemons that are running
# move onto the new binary. Failures come as a notification; everything is logged to
# ~/.cache/mars/inbox-install.log.
set -uo pipefail
here=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
cache=${XDG_CACHE_HOME:-$HOME/.cache}/mars
prefix=${MARS_PREFIX:-/usr}
bin=$prefix/bin/mars-inbox
mkdir -p "$cache"
exec 9>"$cache/inbox-install.lock"
flock -n 9 || exit 0 # one at a time; the one running finishes the job
exec >"$cache/inbox-install.log" 2>&1

fail() {
  echo "$1"
  notify-send -a Inbox -h boolean:x-mars-own:true -u critical "Inbox: $1" "See ~/.cache/mars/inbox-install.log"
  exit 1
}

# Built already from exactly this source? Then there's nothing to do (and no cargo to start).
want=$(cd "$here" && find Cargo.toml Cargo.lock Makefile src -type f -print0 | LC_ALL=C sort -z | xargs -0 sha1sum | sha1sum)
[ -x "$bin" ] && [ "$(cat "$cache/inbox.stamp" 2>/dev/null)" = "$want" ] && exit 0

command -v cargo >/dev/null || fail "needs Rust (cargo) to build"
first=0
[ -x "$bin" ] || first=1
if [ $first = 1 ] && [ "$(df --output=avail -BM "$cache" | tail -1 | tr -dc 0-9)" -lt 3000 ]; then
  fail "needs about 3 GB free to build"
fi
# quietly: it shares the machine with whatever you're doing
nice -n 15 make -s -C "$here" install PREFIX="$prefix" || fail "couldn't build"
echo "$want" >"$cache/inbox.stamp"

# A running daemon holds the binary it started from: move each onto the new one.
systemctl --user list-units --state=active --plain --no-legend 'mars-inbox@*.service' |
  while read -r unit _; do systemctl --user restart "$unit"; done
exit 0
