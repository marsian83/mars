#ifndef NIGHTLIGHT_H
#define NIGHTLIGHT_H

#include <poll.h>
#include <stdbool.h>
#include <stdint.h>
#include <wayland-client.h>

#include "hyprland-ctm-control-v1-client-protocol.h"
#include "schedule.h"

#define MAX_OUTPUTS 16
#define NS_PER_SECOND 1000000000LL
#define REDRAW_HOLD_NS 150000000LL

struct output {
    uint32_t name;
    struct wl_output *proxy;
};

enum fd_slot {
    FD_WAYLAND,
    FD_LISTEN,
    FD_SIGNAL,
    FD_FRAME,
    FD_SCHEDULE,
    FD_RETRY,
    FD_REDRAW,
    FD_PREVIEW,
    FD_ZONE,
    FD_COUNT
};

struct nightlight {
    struct wl_display *display;
    struct wl_registry *registry;
    struct hyprland_ctm_control_manager_v1 *ctm;
    uint32_t ctm_name;
    uint32_t ctm_version;
    bool told_blocked;
    struct output outputs[MAX_OUTPUTS];
    int output_count;

    struct config config;
    struct place place;
    char config_path[512];

    struct hold hold;
    char override_path[512];

    double shown;
    double fade_from;
    double fade_to;
    long long fade_started;
    bool fading;

    bool previewing;
    double preview;

    wl_fixed_t sent[3];
    bool must_send;
    int light_on;
    char state_path[512];
    char state_line[256];
    char hypr_socket[512];
    int restore_damage_tracking;
    bool redrawing;
    char socket_path[512];

    struct pollfd fds[FD_COUNT];
    bool quit;
};

#endif
