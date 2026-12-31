CXX      ?= g++
CXXFLAGS ?= -O2
CXXFLAGS += -shared -fPIC -std=c++2b -Wall -Wextra -s -I../shared
ifeq ($(CXX),g++)
    CXXFLAGS += --no-gnu-unique
endif
TESTFLAGS = -O1 -std=c++2b -Wall -Wextra
PKGS     = pixman-1 libdrm hyprland libeis-1.0 libinput libudev wayland-server xkbcommon
PREFIX  ?= /usr
DEST     = $(DESTDIR)$(PREFIX)/lib/mars/plugins

SRC    := $(wildcard *.cpp)
HDR    := $(wildcard *.hpp)
SHARED := $(wildcard ../shared/mars_hypr/*.hpp ../shared/mars_hypr/*/*.hpp)

all: mars-float.so

FEEL_NAMES = ENTER LEAVE FADE UNFOLD LEAP GATHER
include ../shared/feels.mk

HYPR_VERSION_H = /usr/include/hyprland/src/version.h
HYPR_STAMP     = .hyprland-version.h
$(shell cmp -s $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null || cp $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null)

mars-float.so: $(SRC) $(HDR) feels.hpp $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

PART_TEST = test/part_test

$(PART_TEST): $(PART_TEST).cpp part.hpp Makefile
	$(CXX) $(TESTFLAGS) $< -o $@ `pkg-config --cflags --libs hyprutils`

test: $(PART_TEST)
	./$(PART_TEST)

install: mars-float.so
	install -C -Dm755 mars-float.so $(DEST)/mars-float.so

clean:
	rm -f mars-float.so feels.hpp $(PART_TEST) $(HYPR_STAMP)

.PHONY: all install clean test
