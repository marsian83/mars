// A scripted virtual pointer for the rig: stdin lines move it, press and release its buttons, wait, glide and scroll (README.md).
#define _POSIX_C_SOURCE 200809L
#include <linux/input-event-codes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <wayland-client.h>
#include "vp.h"

static struct wl_display* display;
static struct wl_seat* seat;
static struct zwlr_virtual_pointer_manager_v1* manager;
static struct zwlr_virtual_pointer_v1* pointer;
static uint32_t extentW = 1920, extentH = 1080;
static double atX, atY;

static void onGlobal(void* data, struct wl_registry* registry, uint32_t name, const char* interface, uint32_t version) {
    (void)data;
    (void)version;
    if (!strcmp(interface, wl_seat_interface.name))
        seat = wl_registry_bind(registry, name, &wl_seat_interface, 1);
    else if (!strcmp(interface, zwlr_virtual_pointer_manager_v1_interface.name))
        manager = wl_registry_bind(registry, name, &zwlr_virtual_pointer_manager_v1_interface, 1);
}

static void onGlobalRemoved(void* data, struct wl_registry* registry, uint32_t name) {
    (void)data;
    (void)registry;
    (void)name;
}

static const struct wl_registry_listener registryListener = {onGlobal, onGlobalRemoved};

static uint32_t nowMs(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint32_t)(t.tv_sec * 1000 + t.tv_nsec / 1000000);
}

static void sleepMs(double ms) {
    if (ms <= 0)
        return;
    struct timespec t = {(time_t)(ms / 1000), (long)((ms - (double)(time_t)(ms / 1000) * 1000) * 1e6)};
    nanosleep(&t, NULL);
}

static void moveTo(double x, double y) {
    atX = x;
    atY = y;
    zwlr_virtual_pointer_v1_motion_absolute(pointer, nowMs(), (uint32_t)(x < 0 ? 0 : x), (uint32_t)(y < 0 ? 0 : y), extentW, extentH);
    zwlr_virtual_pointer_v1_frame(pointer);
    wl_display_flush(display);
}

static void press(int down, int right) {
    zwlr_virtual_pointer_v1_button(pointer, nowMs(), right ? BTN_RIGHT : BTN_LEFT, down ? WL_POINTER_BUTTON_STATE_PRESSED : WL_POINTER_BUTTON_STATE_RELEASED);
    zwlr_virtual_pointer_v1_frame(pointer);
    wl_display_flush(display);
}

static void glide(double toX, double toY, double ms, int steps) {
    const double fromX = atX, fromY = atY;
    if (steps < 1)
        steps = 1;
    for (int i = 1; i <= steps; i++) {
        moveTo(fromX + (toX - fromX) * i / steps, fromY + (toY - fromY) * i / steps);
        sleepMs(ms / steps);
    }
}

static void nudge(double dx, double dy, double ms, int steps) {
    if (steps < 1)
        steps = 1;
    for (int i = 1; i <= steps; i++) {
        atX += dx / steps;
        atY += dy / steps;
        zwlr_virtual_pointer_v1_motion(pointer, nowMs(), wl_fixed_from_double(dx / steps), wl_fixed_from_double(dy / steps));
        zwlr_virtual_pointer_v1_frame(pointer);
        wl_display_flush(display);
        sleepMs(ms / steps);
    }
}

// Fingers on a touchpad, then lifted: the last event is the stop that a wheel never sends. The
// source goes after the axis, as Hyprland starts a new event at each axis.
static void scroll(double dy, double ms, int steps, int lift) {
    if (steps < 1)
        steps = 1;
    for (int i = 0; i < steps; i++) {
        zwlr_virtual_pointer_v1_axis(pointer, nowMs(), WL_POINTER_AXIS_VERTICAL_SCROLL, wl_fixed_from_double(dy / steps));
        zwlr_virtual_pointer_v1_axis_source(pointer, WL_POINTER_AXIS_SOURCE_FINGER);
        zwlr_virtual_pointer_v1_frame(pointer);
        wl_display_flush(display);
        sleepMs(ms / steps);
    }
    if (!lift)
        return;
    zwlr_virtual_pointer_v1_axis_source(pointer, WL_POINTER_AXIS_SOURCE_FINGER);
    zwlr_virtual_pointer_v1_axis_stop(pointer, nowMs(), WL_POINTER_AXIS_VERTICAL_SCROLL);
    zwlr_virtual_pointer_v1_frame(pointer);
    wl_display_flush(display);
}

static void turnWheel(int notches) {
    const int way = notches < 0 ? -1 : 1;
    for (int i = 0; i != notches; i += way) {
        zwlr_virtual_pointer_v1_axis_source(pointer, WL_POINTER_AXIS_SOURCE_WHEEL);
        zwlr_virtual_pointer_v1_axis_discrete(pointer, nowMs(), WL_POINTER_AXIS_VERTICAL_SCROLL, wl_fixed_from_int(15 * way), way);
        zwlr_virtual_pointer_v1_frame(pointer);
        wl_display_flush(display);
        sleepMs(30);
    }
}

static void run(const char* line) {
    double x, y, ms;
    int    steps, lift;
    if (sscanf(line, "a %lf %lf", &x, &y) == 2)
        moveTo(x, y);
    else if (line[0] == 'd' || line[0] == 'u')
        press(line[0] == 'd', line[1] == 'r');
    else if (sscanf(line, "s %lf", &ms) == 1)
        sleepMs(ms);
    else if (sscanf(line, "g %lf %lf %lf %d", &x, &y, &ms, &steps) == 4)
        glide(x, y, ms, steps);
    else if (sscanf(line, "r %lf %lf %lf %d", &x, &y, &ms, &steps) == 4)
        nudge(x, y, ms, steps);
    else if (sscanf(line, "f %lf %lf %d %d", &y, &ms, &steps, &lift) == 4)
        scroll(y, ms, steps, lift);
    else if (sscanf(line, "w %d", &steps) == 1)
        turnWheel(steps);
    else if (line[0] != '\n' && line[0] != '#')
        fprintf(stderr, "vptr: unknown line: %s", line);
}

int main(int argc, char** argv) {
    if (argc > 2) {
        extentW = (uint32_t)atoi(argv[1]);
        extentH = (uint32_t)atoi(argv[2]);
    }
    display = wl_display_connect(NULL);
    if (!display) {
        fprintf(stderr, "vptr: no Wayland display\n");
        return 1;
    }
    struct wl_registry* registry = wl_display_get_registry(display);
    wl_registry_add_listener(registry, &registryListener, NULL);
    wl_display_roundtrip(display);
    if (!manager) {
        fprintf(stderr, "vptr: the compositor has no virtual pointer manager\n");
        return 1;
    }
    pointer = zwlr_virtual_pointer_manager_v1_create_virtual_pointer(manager, seat);
    wl_display_roundtrip(display);

    char line[256];
    while (fgets(line, sizeof line, stdin)) {
        run(line);
        wl_display_roundtrip(display);
    }
    sleepMs(50);
    wl_display_roundtrip(display);
    return 0;
}
