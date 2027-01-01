# Build:   make
# Install: make install   (to $(DESTDIR)$(PREFIX)/lib/mars/plugins, PREFIX /usr unless given; safe while loaded)
# Load:    hyprctl plugin load $MARS_PREFIX/lib/mars/plugins/mars-hyprskeleton.so
# Rig test: make rig-test (private headless Hyprlands and a scripted keyboard: rig/waiting)
# Rebuild after every Hyprland update; a stale build refuses to load (no crash).

CXX      ?= g++
CXXFLAGS ?= -O2
CXXFLAGS += -shared -fPIC -std=c++2b -Wall -Wextra -s -I../shared
# Default symbol visibility is required: Hyprland's globals (g_layoutManager etc.)
# are C++ inline variables in its headers, and only resolve to the running
# compositor's copies when visible. Each plugin keeps its names in its own named namespace (mars_hyprskeleton).
ifeq ($(CXX),g++)
    CXXFLAGS += --no-gnu-unique
endif
PKGS     = pixman-1 libdrm hyprland hyprgraphics libeis-1.0 pangocairo libinput libudev wayland-server xkbcommon
PREFIX  ?= /usr
DEST     = $(DESTDIR)$(PREFIX)/lib/mars/plugins

all: mars-hyprskeleton.so

# Rebuild whenever Hyprland changes. The stamp is a copy of version.h, refreshed
# only when its contents differ (pacman keeps the package's file dates).
HYPR_VERSION_H = /usr/include/hyprland/src/version.h
HYPR_STAMP     = .hyprland-version.h
$(shell cmp -s $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null || cp $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null)

SRC := $(wildcard *.cpp)
HDR := $(wildcard *.hpp)
SHARED := $(wildcard ../shared/mars_hypr/*.hpp ../shared/mars_hypr/*/*.hpp)

FEEL_NAMES = ENTER LEAVE FADE FIT UNFOLD LEAVE_LIMIT_MS
include ../shared/feels.mk

mars-hyprskeleton.so: $(SRC) $(HDR) feels.hpp $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

../mars-float/mars-float.so ../mars-copilot/rig/fake-keyboard.so:
	$(MAKE) -C ../$(word 2,$(subst /, ,$@)) $(patsubst ../$(word 2,$(subst /, ,$@))/%,%,$@)

rig-test: mars-hyprskeleton.so ../mars-float/mars-float.so ../mars-copilot/rig/fake-keyboard.so
	./rig/waiting

install: mars-hyprskeleton.so
	install -C -Dm755 mars-hyprskeleton.so $(DEST)/mars-hyprskeleton.so

clean:
	rm -f mars-hyprskeleton.so feels.hpp $(HYPR_STAMP)

.PHONY: all install clean rig-test ../mars-float/mars-float.so ../mars-copilot/rig/fake-keyboard.so
