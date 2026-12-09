CC     ?= cc
CFLAGS ?= -O2
CFLAGS += -std=c11 -Wall -Wextra -Wconversion $(shell pkg-config --cflags gio-unix-2.0)
LIBS    = $(shell pkg-config --libs gio-unix-2.0)
PREFIX ?= /usr
LIBEXEC = $(DESTDIR)$(PREFIX)/lib/mars/libexec

all: mars-mount

mars-mount: mount.c
	$(CC) $(CFLAGS) -s -o $@ $< $(LIBS)

install: mars-mount
	install -C -Dm755 mars-mount $(LIBEXEC)/mars-mount

clean:
	rm -f mars-mount

.PHONY: all install clean
