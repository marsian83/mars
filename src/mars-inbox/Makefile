# `make install PREFIX=... DESTDIR=...` puts mars-inbox in $(PREFIX)/bin (PREFIX /usr unless given).
PREFIX ?= /usr
BIN     = $(DESTDIR)$(PREFIX)/bin
TARGET = $(or $(XDG_CACHE_HOME),$(HOME)/.cache)/mars/inbox-target

all:
	cargo build --release --locked --target-dir $(TARGET)

install: all
	install -Dm755 $(TARGET)/release/mars-inbox $(BIN)/mars-inbox.new
	mv -f $(BIN)/mars-inbox.new $(BIN)/mars-inbox

test:
	cargo test --release --target-dir $(TARGET)

check:
	tools/check

.PHONY: all install test check
