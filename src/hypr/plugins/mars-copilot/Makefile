# Build:     make
# Install:   make install   (to $(DESTDIR)$(PREFIX)/lib/mars/plugins, PREFIX /usr unless given; safe while loaded)
# Test:      make test      (the sequence, without Hyprland)
# Rig test:  make rig-test  (a private headless Hyprland and a scripted keyboard: rig/run, and
#                            rig/key-watch for how a machine without a key record learns the key)
# Rebuild after every Hyprland update; a stale build refuses to load (no crash).

CXX      ?= g++
CXXFLAGS ?= -O2
CXXFLAGS += -shared -fPIC -std=c++2b -Wall -Wextra -s -I../shared
# Default symbol visibility is required: Hyprland's globals are C++ inline variables in its
# headers, and only resolve to the running compositor's copies when visible (mars-press/Makefile).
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

all: mars-copilot.so

HYPR_VERSION_H = /usr/include/hyprland/src/version.h
HYPR_STAMP     = .hyprland-version.h
$(shell cmp -s $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null || cp $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null)

mars-copilot.so: $(SRC) $(HDR) $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

test/sequence_test: test/sequence_test.cpp sequence.cpp sequence.hpp Makefile
	$(CXX) $(TESTFLAGS) test/sequence_test.cpp sequence.cpp -o $@

test: test/sequence_test
	./test/sequence_test

rig/fake-keyboard.so: rig/fake_keyboard.cpp $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) rig/fake_keyboard.cpp -o $@ `pkg-config --cflags $(PKGS)`

rig-test: mars-copilot.so rig/fake-keyboard.so
	./rig/run
	./rig/key-watch

install: mars-copilot.so
	install -C -Dm755 mars-copilot.so $(DEST)/mars-copilot.so

clean:
	rm -f mars-copilot.so test/sequence_test rig/fake-keyboard.so $(HYPR_STAMP)

.PHONY: all install clean test rig-test
