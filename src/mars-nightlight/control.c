#include <sys/timerfd.h>
#include <time.h>

#include "control.h"
#include "fade.h"
#include "nightlight.h"
#include "settings.h"
#include "state.h"
#include "timers.h"

#define PREVIEW_HOLD_NS 2000000000LL

void refresh(struct nightlight *n) {
    struct plan p = shade_at(&n->config, &n->place, n->hold, time(NULL));
    if (p.hold.kind != n->hold.kind || p.hold.until != n->hold.until) {
        n->hold = p.hold;
        save_override(n);
    }
    move_to(n, n->previewing ? n->preview : p.mired);
    n->light_on = p.on;
    write_state(n, &p);
    struct itimerspec at = {.it_value = {p.next_wake, 0}};
    timerfd_settime(n->fds[FD_SCHEDULE].fd, TFD_TIMER_ABSTIME | TFD_TIMER_CANCEL_ON_SET, &at, NULL);
}

void reload(struct nightlight *n) {
    tzset();
    load_settings(n);
    n->hold = hold_again(&n->config, &n->place, n->hold, time(NULL));
    save_override(n);
    refresh(n);
}

void set_wanted(struct nightlight *n, bool on) {
    n->hold = hold_for(&n->config, &n->place, on, time(NULL));
    save_override(n);
    refresh(n);
}

void show_preview(struct nightlight *n, double kelvin) {
    if (!(kelvin >= WARMEST_KELVIN))
        kelvin = WARMEST_KELVIN;
    if (kelvin > NEUTRAL_KELVIN)
        kelvin = NEUTRAL_KELVIN;
    n->previewing = true;
    n->preview = 1e6 / kelvin;
    arm_relative(n->fds[FD_PREVIEW].fd, PREVIEW_HOLD_NS, 0);
    move_to(n, n->preview);
}

void end_preview(struct nightlight *n) {
    n->previewing = false;
    refresh(n);
}
