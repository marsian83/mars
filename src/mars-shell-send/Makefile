# mars-shell-send: the ~1 ms way to talk to the running shell, either one (send.c).
# `make install PREFIX=... DESTDIR=...` puts it in $(PREFIX)/bin (PREFIX /usr unless given).
CC     ?= cc
CFLAGS ?= -O2
CFLAGS += -std=c11 -Wall -Wextra -D_DEFAULT_SOURCE
PREFIX ?= /usr
BIN     = $(DESTDIR)$(PREFIX)/bin

all: mars-shell-send

mars-shell-send: send.c
	$(CC) $(CFLAGS) -s -o $@ $<

install: mars-shell-send
	install -Dm755 mars-shell-send $(BIN)/mars-shell-send

clean:
	rm -f mars-shell-send

.PHONY: all install clean
