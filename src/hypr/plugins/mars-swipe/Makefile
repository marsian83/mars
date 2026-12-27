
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

all: mars-swipe.so

FEEL_NAMES = SLIDE RIGID
include ../shared/feels.mk

# mix.cpp uses parts of Hyprland that can change what they do without an error, in a bugfix release too: any
# version not named here gets no fade. Before adding one: CONTEXT.md.
MIX_CHECKED_ON   = 0.57.2
HYPRLAND_VERSION := $(shell pkg-config --modversion hyprland)
CXXFLAGS         += $(if $(filter $(MIX_CHECKED_ON),$(HYPRLAND_VERSION)),-DMIX_CHECKED)

HYPR_VERSION_H = /usr/include/hyprland/src/version.h
HYPR_STAMP     = .hyprland-version.h
$(shell cmp -s $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null || cp $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null)

mars-swipe.so: $(SRC) $(HDR) feels.hpp $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

# The same plugin as a Hyprland it wasn't checked on gets it.
rig/unchecked.so: HYPRLAND_VERSION = none
rig/unchecked.so: $(SRC) $(HDR) feels.hpp $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

rig/fake-fingers.so: rig/fake_fingers.cpp $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) rig/fake_fingers.cpp -o $@ `pkg-config --cflags $(PKGS)`

rig-test: mars-swipe.so rig/unchecked.so rig/fake-fingers.so
	./rig/run

install: mars-swipe.so
	install -C -Dm755 mars-swipe.so $(DEST)/mars-swipe.so

clean:
	rm -f mars-swipe.so feels.hpp rig/unchecked.so rig/fake-fingers.so $(HYPR_STAMP)

.PHONY: all install clean rig-test
