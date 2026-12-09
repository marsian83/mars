# mars-link: the laptop daemon (`mars-link`, the daemon crate). setup.sh runs install.sh, which
# runs `make install` detached: the first build compiles ~200 crates (a few minutes), later ones
# only what changed. The build tree lives in the cache, not in the repo. The Android library
# (android/) is built on its own, for the app (android/CONTEXT.md).
# `make install PREFIX=... DESTDIR=...` (PREFIX /usr unless given): the daemon in
# $(PREFIX)/lib/mars/libexec (the mars-link people type is the script in lib/mars/bin), the
# committed app in $(PREFIX)/share/mars/link.
PREFIX ?= /usr
LIBEXEC = $(DESTDIR)$(PREFIX)/lib/mars/libexec
APP_DIR = $(DESTDIR)$(PREFIX)/share/mars/link
APP     = $(wildcard app/mars-link.apk app/mars-link.apk.version)
TARGET = $(or $(XDG_CACHE_HOME),$(HOME)/.cache)/mars/link-target

all:
	cargo build --release --locked --target-dir $(TARGET) -p mars-link

install: all install-app
	install -Dm755 $(TARGET)/release/mars-link $(LIBEXEC)/mars-link.new
	mv -f $(LIBEXEC)/mars-link.new $(LIBEXEC)/mars-link

install-app:
	$(if $(APP),install -C -Dm644 -t $(APP_DIR) $(APP))

check:
	tools/check

.PHONY: all install install-app check
