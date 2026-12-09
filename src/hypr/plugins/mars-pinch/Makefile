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

SRC := $(wildcard *.cpp)
HDR := $(wildcard *.hpp)
SHARED := $(wildcard ../shared/mars_hypr/*.hpp)

all: mars-pinch.so

HYPR_VERSION_H = /usr/include/hyprland/src/version.h
HYPR_STAMP     = .hyprland-version.h
$(shell cmp -s $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null || cp $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null)

mars-pinch.so: $(SRC) $(HDR) $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

PINCH_TEST = ../shared/test/pinch_test

$(PINCH_TEST): $(PINCH_TEST).cpp $(SHARED) Makefile
	$(CXX) $(TESTFLAGS) -I../shared $< -o $@

test: $(PINCH_TEST)
	./$(PINCH_TEST)

install: mars-pinch.so
	install -C -Dm755 mars-pinch.so $(DEST)/mars-pinch.so

clean:
	rm -f mars-pinch.so $(PINCH_TEST) $(HYPR_STAMP)

.PHONY: all install clean test
