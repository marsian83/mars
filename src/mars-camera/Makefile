# mars-camera: every camera on the machine, owned by the mars-camera system user.
#   mars-camerad         the daemon (mars-camera.service): one v4l2loopback device per camera,
#                        that camera's stream while an app or a preview reads it, the camera
#                        key, the control socket for the session and the feed socket for mars-link
#   mars-camera-stream   one camera's pipeline: Intel's HAL or libcamera for the built-in camera,
#                        v4l2src for a USB camera, a linked device's H.264; its settings file
#                        applies live; Auto framing's face finder opens onnxruntime when it runs
#   make test            the Auto framing motion and face-finder checks, no camera needed
# setup.sh runs `make`; root/apply.sh installs build/ into /usr/lib/mars-camera. A package runs
# `make install PREFIX=/usr DESTDIR=...`, which puts both in $(PREFIX)/lib/mars-camera (with the
# face finder, when face-model.sh put it in build/) and the service, its system user, udev rule
# and module settings from root/etc under $(PREFIX)/lib.
CC     ?= cc
CFLAGS ?= -O2
CFLAGS += -std=c11 -Wall -Wextra -D_GNU_SOURCE
# Both binaries run as a system service and parse what other processes send them
CFLAGS += -fstack-protector-strong -U_FORTIFY_SOURCE -D_FORTIFY_SOURCE=3 -fPIE
LDFLAGS += -pie -Wl,-z,relro,-z,now
OUT     = build
PREFIX ?= /usr
LIBDIR  = $(DESTDIR)$(PREFIX)/lib/mars-camera
SYSLIB  = $(DESTDIR)$(PREFIX)/lib
ROOT    = ../../root/etc
DAEMON  = main.c cameras.c streams.c control.c feed.c
STREAM  = stream.c framer.c framing.c faces.c
STREAM_HEADERS = camera.h denoise.h elements.h framer.h framing.h faces.h picture.h
ONNX_CFLAGS = `pkg-config --cflags libonnxruntime`

all: $(OUT)/mars-camerad $(OUT)/mars-camera-stream

$(OUT):
	mkdir -p $@

$(OUT)/mars-camerad: $(DAEMON) camerad.h camera.h Makefile | $(OUT)
	$(CC) $(CFLAGS) $(LDFLAGS) -s $(DAEMON) -o $@ `pkg-config --cflags --libs libudev libsystemd libacl`

# denoise.c only, for AVX2 (x86-64-v3: ~6 ms a 1080p frame, ~25 ms without): one build for
# every machine, and mars-camera-stream makes no denoiser on a processor without it
$(OUT)/denoise.o: denoise.c denoise.h picture.h Makefile | $(OUT)
	$(CC) $(CFLAGS) -O3 -march=x86-64-v3 -c denoise.c -o $@

$(OUT)/mars-camera-stream: $(STREAM) $(STREAM_HEADERS) $(OUT)/denoise.o Makefile | $(OUT)
	$(CC) $(CFLAGS) $(ONNX_CFLAGS) $(LDFLAGS) -s $(STREAM) $(OUT)/denoise.o -o $@ `pkg-config --cflags --libs gstreamer-1.0 gstreamer-video-1.0 gstreamer-app-1.0 gio-2.0 gio-unix-2.0` -lm

$(OUT)/framing-test: framing_test.c framing.c faces.c framing.h faces.h picture.h Makefile | $(OUT)
	$(CC) $(CFLAGS) $(ONNX_CFLAGS) $(LDFLAGS) framing_test.c framing.c faces.c -o $@ -lm

test: $(OUT)/framing-test
	$(OUT)/framing-test

install: all
	install -Dm755 $(OUT)/mars-camerad $(LIBDIR)/mars-camerad
	install -Dm755 $(OUT)/mars-camera-stream $(LIBDIR)/mars-camera-stream
	install -Dm644 $(ROOT)/systemd/system/mars-camera.service $(SYSLIB)/systemd/system/mars-camera.service
	install -Dm644 $(ROOT)/sysusers.d/mars-camera.conf $(SYSLIB)/sysusers.d/mars-camera.conf
	install -Dm644 $(ROOT)/modprobe.d/mars-camera.conf $(SYSLIB)/modprobe.d/mars-camera.conf
	install -Dm644 $(ROOT)/modules-load.d/mars-camera-loopback.conf $(SYSLIB)/modules-load.d/mars-camera-loopback.conf
	install -Dm644 $(ROOT)/udev/rules.d/73-mars-camera.rules $(SYSLIB)/udev/rules.d/73-mars-camera.rules
	[ ! -f $(OUT)/face-finder.onnx ] || install -Dm644 $(OUT)/face-finder.onnx $(LIBDIR)/face-finder.onnx

clean:
	rm -rf $(OUT)

.PHONY: all install clean test
