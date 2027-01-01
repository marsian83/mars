#!/bin/sh
SB=${SB:?set SB to the demo sandbox folder}
CORE=${CORE:?set CORE to a release mars-core binary}
MARS_PREFIX=${MARS_PREFIX:?set MARS_PREFIX to an install prefix with share/mars in it}
R=${XDG_RUNTIME_DIR:-/tmp}/mars-web-core
mkdir -p "$R"
exec env -i HOME=$SB/home USER=demo LOGNAME=demo XDG_RUNTIME_DIR=$R PATH=$SB/bin \
  DBUS_SYSTEM_BUS_ADDRESS=unix:path=$R/nosys DBUS_SESSION_BUS_ADDRESS=unix:path=$R/nosess MARS_PREFIX=$MARS_PREFIX \
  LANG=C.UTF-8 TZ=UTC RUST_LOG=info \
  "$CORE" --profile dev --dir $R/mars "$@"
