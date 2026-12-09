CC     ?= cc
CFLAGS ?= -O2
CFLAGS += -std=c11 -Wall -Wextra -Wconversion
PREFIX ?= /usr
LIBEXEC = $(DESTDIR)$(PREFIX)/lib/mars/libexec

all: mars-gio-launch

mars-gio-launch: launch.c
	$(CC) $(CFLAGS) -s -o $@ $<

install: mars-gio-launch
	install -Dm755 mars-gio-launch $(LIBEXEC)/mars-gio-launch

clean:
	rm -f mars-gio-launch

.PHONY: all install clean
