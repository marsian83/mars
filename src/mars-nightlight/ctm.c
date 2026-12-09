#include <stdio.h>
#include <string.h>

#include "ctm.h"
#include "hypr.h"
#include "nightlight.h"
#include "timers.h"

#define RETRY_SECONDS 2

void send_shade(struct nightlight *n) {
    if (!n->ctm || n->output_count == 0)
        return;
    double gains[3];
    shade_gains(n->shown, gains);
    wl_fixed_t fixed[3];
    bool same = !n->must_send;
    for (int i = 0; i < 3; i++) {
        fixed[i] = wl_fixed_from_double(gains[i]);
        same = same && fixed[i] == n->sent[i];
    }
    if (same)
        return;
    begin_full_redraws(n);
    wl_fixed_t zero = wl_fixed_from_int(0);
    for (int i = 0; i < n->output_count; i++)
        hyprland_ctm_control_manager_v1_set_ctm_for_output(n->ctm, n->outputs[i].proxy, fixed[0], zero, zero, zero,
                                                           fixed[1], zero, zero, zero, fixed[2]);
    hyprland_ctm_control_manager_v1_commit(n->ctm);
    memcpy(n->sent, fixed, sizeof fixed);
    n->must_send = false;
}

static void ctm_blocked(void *data, struct hyprland_ctm_control_manager_v1 *ctm) {
    struct nightlight *n = data;
    if (!n->told_blocked)
        fprintf(stderr, "mars-nightlight: another program holds the screen's colour (hyprsunset?); waiting\n");
    n->told_blocked = true;
    hyprland_ctm_control_manager_v1_destroy(ctm);
    n->ctm = NULL;
    arm_relative(n->fds[FD_RETRY].fd, RETRY_SECONDS * NS_PER_SECOND, 0);
}

static const struct hyprland_ctm_control_manager_v1_listener ctm_listener = {.blocked = ctm_blocked};

void bind_ctm(struct nightlight *n) {
    n->ctm = wl_registry_bind(n->registry, n->ctm_name, &hyprland_ctm_control_manager_v1_interface, n->ctm_version);
    hyprland_ctm_control_manager_v1_add_listener(n->ctm, &ctm_listener, n);
    n->must_send = true;
    send_shade(n);
}

static void global_added(void *data, struct wl_registry *registry, uint32_t name, const char *interface,
                         uint32_t version) {
    struct nightlight *n = data;
    if (strcmp(interface, wl_output_interface.name) == 0 && n->output_count < MAX_OUTPUTS) {
        n->outputs[n->output_count++] = (struct output){name, wl_registry_bind(registry, name, &wl_output_interface, 1)};
        n->must_send = true;
        send_shade(n);
    } else if (strcmp(interface, hyprland_ctm_control_manager_v1_interface.name) == 0) {
        n->ctm_name = name;
        n->ctm_version = version < 2 ? version : 2;
        bind_ctm(n);
    }
}

static void global_removed(void *data, struct wl_registry *registry, uint32_t name) {
    (void)registry;
    struct nightlight *n = data;
    for (int i = 0; i < n->output_count; i++) {
        if (n->outputs[i].name != name)
            continue;
        wl_output_destroy(n->outputs[i].proxy);
        n->outputs[i] = n->outputs[--n->output_count];
        return;
    }
    if (n->ctm && name == n->ctm_name) {
        hyprland_ctm_control_manager_v1_destroy(n->ctm);
        n->ctm = NULL;
    }
}

const struct wl_registry_listener registry_listener = {.global = global_added, .global_remove = global_removed};
