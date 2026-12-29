# Build:   make
# Install: make install   (to $(DESTDIR)$(PREFIX)/lib/mars/plugins, PREFIX /usr unless given; safe while loaded)
# Load:    hyprctl plugin load $MARS_PREFIX/lib/mars/plugins/mars-scanout.so
# Rebuild after every Hyprland update; a stale build refuses to load (no crash).

CXX      ?= g++
CXXFLAGS ?= -O2
CXXFLAGS += -shared -fPIC -std=c++2b -Wall -Wextra -s -I../shared
# Default symbol visibility is required: Hyprland's globals are C++ inline variables in its
# headers, and only resolve to the running compositor's copies when visible (mars-press/Makefile).
ifeq ($(CXX),g++)
    CXXFLAGS += --no-gnu-unique
endif
PKGS     = pixman-1 libdrm hyprland libinput libudev wayland-server xkbcommon
PREFIX  ?= /usr
DEST     = $(DESTDIR)$(PREFIX)/lib/mars/plugins

SRC := $(wildcard *.cpp)
HDR := $(wildcard *.hpp)
SHARED := $(wildcard ../shared/mars_hypr/*.hpp)

all: mars-scanout.so

HYPR_VERSION_H = /usr/include/hyprland/src/version.h
HYPR_STAMP     = .hyprland-version.h
$(shell cmp -s $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null || cp $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null)

mars-scanout.so: $(SRC) $(HDR) $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

install: mars-scanout.so
	install -C -Dm755 mars-scanout.so $(DEST)/mars-scanout.so

clean:
	rm -f mars-scanout.so $(HYPR_STAMP)

.PHONY: all install clean
