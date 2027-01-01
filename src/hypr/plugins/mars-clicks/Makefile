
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

all: mars-clicks.so

HYPR_VERSION_H = /usr/include/hyprland/src/version.h
HYPR_STAMP     = .hyprland-version.h
$(shell cmp -s $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null || cp $(HYPR_VERSION_H) $(HYPR_STAMP) 2>/dev/null)

mars-clicks.so: $(SRC) $(HDR) $(SHARED) Makefile $(wildcard $(HYPR_STAMP))
	$(CXX) $(CXXFLAGS) $(SRC) -o $@ `pkg-config --cflags $(PKGS)`

../mars-copilot/rig/fake-keyboard.so:
	$(MAKE) -C ../mars-copilot rig/fake-keyboard.so

rig-test: mars-clicks.so ../mars-copilot/rig/fake-keyboard.so
	./rig/run

install: mars-clicks.so
	install -C -Dm755 mars-clicks.so $(DEST)/mars-clicks.so

clean:
	rm -f mars-clicks.so $(HYPR_STAMP)

.PHONY: all install clean rig-test ../mars-copilot/rig/fake-keyboard.so
