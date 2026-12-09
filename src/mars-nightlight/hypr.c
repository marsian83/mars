#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>

#include "hypr.h"
#include "ipc.h"
#include "nightlight.h"
#include "timers.h"

static bool ask_hyprland(const struct nightlight *n, const char *request, char *reply, size_t size) {
    int fd = connect_to(n->hypr_socket);
    if (fd < 0)
        return false;
    struct timeval wait = {0, 200000};
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &wait, sizeof wait);
    size_t len = strlen(request), got = 0;
    bool ok = write(fd, request, len) == (ssize_t)len;
    while (ok && got + 1 < size) {
        ssize_t r = read(fd, reply + got, size - 1 - got);
        if (r <= 0)
            break;
        got += r;
    }
    reply[got] = '\0';
    close(fd);
    return ok && got > 0;
}

static void set_damage_tracking(const struct nightlight *n, int mode) {
    char request[96], reply[64];
    snprintf(request, sizeof request, "/eval hl.config({ debug = { damage_tracking = %d } })", mode);
    ask_hyprland(n, request, reply, sizeof reply);
}

void begin_full_redraws(struct nightlight *n) {
    arm_relative(n->fds[FD_REDRAW].fd, REDRAW_HOLD_NS, 0);
    if (n->redrawing || !n->hypr_socket[0])
        return;
    char reply[64];
    int mode;
    n->redrawing = true;
    n->restore_damage_tracking = -1;
    if (!ask_hyprland(n, "/getoption debug:damage_tracking", reply, sizeof reply) ||
        sscanf(reply, "int: %d", &mode) != 1 || mode == 0)
        return;
    n->restore_damage_tracking = mode;
    set_damage_tracking(n, 0);
}

void end_full_redraws(struct nightlight *n) {
    if (n->redrawing && n->restore_damage_tracking >= 0)
        set_damage_tracking(n, n->restore_damage_tracking);
    n->redrawing = false;
}
