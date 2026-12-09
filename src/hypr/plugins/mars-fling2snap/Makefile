CXX      ?= g++
CXXFLAGS ?= -O2
CXXFLAGS += -shared -fPIC -std=c++2b -Wall -Wextra -s -I../shared
ifeq ($(CXX),g++)
    CXXFLAGS += --no-gnu-unique
endif
TESTFLAGS = -O1 -std=c++2b -Wall -Wextra
PKGS      = pixman-1 libdrm hyprland libinput libudev wayland-server xkbcommon
PREFIX   ?= /usr
DEST      = $(DESTDIR)$(PREFIX)/lib/mars/plugins

SRC    := $(wildcard *.cpp)
HDR    := $(wildcard *.hpp)
SHARED := $(wildcard ../shared/mars_hypr/*.hpp)

all: mars-fling2snap.so

HYPR_VERSION_H = /usr/include/hyprland/src/version.h
HYPR_STAMP     = .hyprland-version.h
$(shell cmp -s $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null || cp $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null)

FEEL_NAMES = THROW
include ../shared/feels.mk

mars-fling2snap.so: $(SRC) $(HDR) feels.hpp $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

THROW_TEST = ../shared/test/throw_test

$(THROW_TEST): $(THROW_TEST).cpp $(SHARED) Makefile
	$(CXX) $(TESTFLAGS) -I../shared $< -o $@

test: $(THROW_TEST)
	./$(THROW_TEST)

install: mars-fling2snap.so
	install -C -Dm755 mars-fling2snap.so $(DEST)/mars-fling2snap.so

clean:
	rm -f mars-fling2snap.so feels.hpp $(THROW_TEST) $(HYPR_STAMP)

.PHONY: all install clean test
