# mars-nightlight: the night light. Fades the screen warmer through Hyprland's CTM protocol on
# the schedule in $XDG_STATE_HOME/mars/nightlight.conf (written by mars-core; see CONTEXT.md).
#   mars-nightlight --daemon             holds the screen's colour (mars-nightlight.service)
#   mars-nightlight on|off|toggle|status|reload|preview KELVIN   prints "on" or "off"
# sun.c, zone.c and schedule.c hold the timing with no Wayland; `make check` tests them with fixed
# dates, TZ and the zone files in tests/zoneinfo.
# hyprland-ctm-control-v1.xml is vendored from hyprland-protocols (only a build dependency of
# Hyprland, so not installed).
# `make install PREFIX=... DESTDIR=...` puts it in $(PREFIX)/bin (PREFIX /usr unless given);
# install -C keeps an unchanged binary, so the running daemon
# isn't restarted (a restart shows the screen untinted for a moment).
CC     ?= cc
CFLAGS ?= -O2
CFLAGS += -std=c11 -Wall -Wextra -D_GNU_SOURCE
PREFIX ?= /usr
BIN     = $(DESTDIR)$(PREFIX)/bin
PROTO   = hyprland-ctm-control-v1
CORE    = sun.c zone.c schedule.c
HEADERS = sun.h zone.h schedule.h
APP     = main.c daemon.c control.c ctm.c fade.c hypr.c ipc.c settings.c state.c timers.c
APP_HEADERS = nightlight.h daemon.h control.h ctm.h fade.h hypr.h ipc.h settings.h state.h timers.h

all: mars-nightlight

$(PROTO)-client-protocol.h: $(PROTO).xml
	wayland-scanner client-header $< $@

$(PROTO)-protocol.c: $(PROTO).xml
	wayland-scanner private-code $< $@

mars-nightlight: $(APP) $(APP_HEADERS) $(CORE) $(HEADERS) $(PROTO)-protocol.c $(PROTO)-client-protocol.h Makefile
	$(CC) $(CFLAGS) -s -I. $(APP) $(CORE) $(PROTO)-protocol.c -o $@ `pkg-config --cflags --libs wayland-client` -lm

mars-nightlight-test: tests/test.c $(CORE) $(HEADERS) Makefile
	$(CC) $(CFLAGS) -I. tests/test.c $(CORE) -o $@ -lm

check: mars-nightlight-test
	./mars-nightlight-test tests/zoneinfo

install: mars-nightlight
	install -C -Dm755 mars-nightlight $(BIN)/mars-nightlight

clean:
	rm -f mars-nightlight mars-nightlight-test $(PROTO)-client-protocol.h $(PROTO)-protocol.c

.PHONY: all check install clean
