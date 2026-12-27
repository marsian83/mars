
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

HYPR_VERSION_H = /usr/include/hyprland/src/version.h
HYPR_STAMP     = .hyprland-version.h
$(shell cmp -s $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null || cp $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null)

mars-swipe.so: $(SRC) $(HDR) feels.hpp $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

install: mars-swipe.so
	install -C -Dm755 mars-swipe.so $(DEST)/mars-swipe.so

clean:
	rm -f mars-swipe.so feels.hpp $(HYPR_STAMP)

.PHONY: all install clean
