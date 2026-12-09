# Build:   make
# Install: make install   (to $(DESTDIR)$(PREFIX)/lib/mars/plugins, PREFIX /usr unless given; safe while loaded)
# Load:    hyprctl plugin load $MARS_PREFIX/lib/mars/plugins/mars-press.so
# Rebuild after every Hyprland update; a stale build refuses to load (no crash).

CXX      ?= g++
CXXFLAGS ?= -O2
CXXFLAGS += -shared -fPIC -std=c++2b -Wall -Wextra -s -I../shared
# Default symbol visibility is required: Hyprland's globals (g_pHyprRenderer etc.)
# are C++ inline variables in its headers, and only resolve to the running
# compositor's copies when visible. -fvisibility=hidden gives the plugin its own
# null copies and crashes. Internal names stay private in the named namespace mars_press,
# which every source file opens.
ifeq ($(CXX),g++)
    CXXFLAGS += --no-gnu-unique
endif
PKGS     = pixman-1 libdrm hyprland pangocairo libinput libudev wayland-server xkbcommon
PREFIX  ?= /usr
DEST     = $(DESTDIR)$(PREFIX)/lib/mars/plugins
SRC     := $(wildcard *.cpp)
HDR     := $(wildcard *.hpp)
SHARED   = $(wildcard ../shared/mars_hypr/*.hpp)

all: mars-press.so

# Rebuild whenever Hyprland changes. Not by version.h's mtime: pacman keeps the
# package's file dates, so an updated header can look older than the last build.
# The stamp is a copy of version.h, refreshed (new mtime) only when its contents differ.
HYPR_VERSION_H = /usr/include/hyprland/src/version.h
HYPR_STAMP     = .hyprland-version.h
$(shell cmp -s $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null || cp $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null)

mars-press.so: $(SRC) $(HDR) $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

install: mars-press.so
	install -C -Dm755 mars-press.so $(DEST)/mars-press.so

clean:
	rm -f mars-press.so $(HYPR_STAMP)

.PHONY: all install clean
