#include <math.h>

#include "ctm.h"
#include "fade.h"
#include "nightlight.h"
#include "timers.h"

#define FADE_NS 700000000LL
#define FRAME_NS 8333333LL
#define BARELY_MIRED 12.0

static double ease_out_cubic(double t) {
    double u = 1.0 - t;
    return 1.0 - u * u * u;
}

static bool barely_differs(double a, double b) {
    return fabs(a - b) < BARELY_MIRED;
}

void move_to(struct nightlight *n, double target) {
    if (n->fading && barely_differs(n->fade_to, target) && !barely_differs(n->fade_from, target)) {
        n->fade_to = target;
        return;
    }
    if (!n->fading && barely_differs(n->shown, target)) {
        n->shown = target;
        send_shade(n);
        return;
    }
    n->fade_from = n->shown;
    n->fade_to = target;
    n->fade_started = monotonic_ns();
    if (!n->fading)
        arm_relative(n->fds[FD_FRAME].fd, 1, FRAME_NS);
    n->fading = true;
}

void step_fade(struct nightlight *n) {
    double progress = (double)(monotonic_ns() - n->fade_started) / FADE_NS;
    if (progress >= 1.0) {
        n->shown = n->fade_to;
        n->fading = false;
        disarm(n->fds[FD_FRAME].fd);
    } else {
        n->shown = n->fade_from + (n->fade_to - n->fade_from) * ease_out_cubic(progress);
    }
    send_shade(n);
}
