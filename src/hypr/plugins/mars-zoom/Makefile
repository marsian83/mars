# Build:   make
# Install: make install   (to $(DESTDIR)$(PREFIX)/lib/mars/plugins, PREFIX /usr unless given; safe while loaded)
# Test:    make test      (the steps, without Hyprland)
# Rig test: make rig-test (a private headless Hyprland: rig/run)
# Load:    hyprctl plugin load $MARS_PREFIX/lib/mars/plugins/mars-zoom.so
# Rebuild after every Hyprland update; a stale build refuses to load (no crash).

CXX      ?= g++
CXXFLAGS ?= -O2
CXXFLAGS += -shared -fPIC -std=c++2b -Wall -Wextra -s -I../shared
ifeq ($(CXX),g++)
    CXXFLAGS += --no-gnu-unique
endif
PKGS     = pixman-1 libdrm hyprland libinput libudev wayland-server xkbcommon
PREFIX  ?= /usr
DEST     = $(DESTDIR)$(PREFIX)/lib/mars/plugins

SRC := $(wildcard *.cpp)
HDR := $(wildcard *.hpp)
SHARED := $(wildcard ../shared/mars_hypr/*.hpp)

all: mars-zoom.so

HYPR_VERSION_H = /usr/include/hyprland/src/version.h
HYPR_STAMP     = .hyprland-version.h
$(shell cmp -s $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null || cp $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null)

mars-zoom.so: $(SRC) $(HDR) $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

TESTFLAGS = -O1 -g -std=c++2b -Wall -Wextra
test/levels_test: test/levels_test.cpp levels.hpp Makefile
	$(CXX) $(TESTFLAGS) test/levels_test.cpp -o $@

test: test/levels_test
	./test/levels_test

rig-test: mars-zoom.so
	./rig/run

install: mars-zoom.so
	install -C -Dm755 mars-zoom.so $(DEST)/mars-zoom.so

clean:
	rm -f mars-zoom.so test/levels_test $(HYPR_STAMP)

.PHONY: all install clean test rig-test
