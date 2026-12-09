#include <errno.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/signalfd.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/timerfd.h>
#include <time.h>
#include <unistd.h>

#include "control.h"
#include "ctm.h"
#include "daemon.h"
#include "fade.h"
#include "hypr.h"
#include "ipc.h"
#include "nightlight.h"
#include "settings.h"
#include "state.h"
#include "timers.h"

static void answer(struct nightlight *n) {
    int client = accept4(n->fds[FD_LISTEN].fd, NULL, NULL, SOCK_CLOEXEC);
    if (client < 0)
        return;
    struct timeval wait = {0, 200000};
    setsockopt(client, SOL_SOCKET, SO_RCVTIMEO, &wait, sizeof wait);
    char line[64] = {0};
    ssize_t got = read(client, line, sizeof line - 1);
    if (got > 0) {
        line[strcspn(line, "\r\n")] = '\0';
        char *argument = line + strcspn(line, " \t");
        if (*argument)
            *argument++ = '\0';
        argument = trimmed(argument);
        char *end = NULL;
        double kelvin = strtod(argument, &end);
        if (strcmp(line, "on") == 0)
            set_wanted(n, true);
        else if (strcmp(line, "off") == 0)
            set_wanted(n, false);
        else if (strcmp(line, "toggle") == 0)
            set_wanted(n, n->light_on != 1);
        else if (strcmp(line, "reload") == 0)
            reload(n);
        else if (strcmp(line, "preview") == 0 && end != argument && *end == '\0')
            show_preview(n, kelvin);
        const char *reply = n->light_on == 1 ? "on\n" : "off\n";
        if (write(client, reply, strlen(reply)) < 0)
            fprintf(stderr, "mars-nightlight: reply: %s\n", strerror(errno));
    }
    close(client);
}

static int signal_fd(void) {
    sigset_t mask;
    sigemptyset(&mask);
    sigaddset(&mask, SIGTERM);
    sigaddset(&mask, SIGINT);
    sigaddset(&mask, SIGHUP);
    sigprocmask(SIG_BLOCK, &mask, NULL);
    return signalfd(-1, &mask, SFD_CLOEXEC | SFD_NONBLOCK);
}

static void on_signal(struct nightlight *n) {
    struct signalfd_siginfo info;
    while (read(n->fds[FD_SIGNAL].fd, &info, sizeof info) == sizeof info) {
        if (info.ssi_signo == SIGHUP)
            reload(n);
        else
            n->quit = true;
    }
}

static bool pump_wayland(struct nightlight *n) {
    while (wl_display_prepare_read(n->display) != 0)
        if (wl_display_dispatch_pending(n->display) < 0)
            return false;
    if (wl_display_flush(n->display) < 0 && errno != EAGAIN) {
        wl_display_cancel_read(n->display);
        return false;
    }
    if (poll(n->fds, FD_COUNT, -1) < 0) {
        wl_display_cancel_read(n->display);
        return errno == EINTR;
    }
    if (n->fds[FD_WAYLAND].revents & (POLLIN | POLLERR | POLLHUP)) {
        if (wl_display_read_events(n->display) < 0)
            return false;
    } else {
        wl_display_cancel_read(n->display);
    }
    return wl_display_dispatch_pending(n->display) >= 0;
}

int run_daemon(struct nightlight *n) {
    int existing = connect_to(n->socket_path);
    if (existing >= 0) {
        close(existing);
        return 0;
    }
    n->display = wl_display_connect(NULL);
    if (!n->display) {
        fprintf(stderr, "mars-nightlight: no Wayland display\n");
        return 1;
    }
    n->fds[FD_WAYLAND] = (struct pollfd){wl_display_get_fd(n->display), POLLIN, 0};
    n->fds[FD_LISTEN] = (struct pollfd){listen_on(n->socket_path), POLLIN, 0};
    n->fds[FD_SIGNAL] = (struct pollfd){signal_fd(), POLLIN, 0};
    n->fds[FD_FRAME] = (struct pollfd){timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK), POLLIN, 0};
    n->fds[FD_SCHEDULE] = (struct pollfd){timerfd_create(CLOCK_REALTIME, TFD_CLOEXEC | TFD_NONBLOCK), POLLIN, 0};
    n->fds[FD_RETRY] = (struct pollfd){timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK), POLLIN, 0};
    n->fds[FD_REDRAW] = (struct pollfd){timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK), POLLIN, 0};
    n->fds[FD_PREVIEW] = (struct pollfd){timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK), POLLIN, 0};
    n->fds[FD_ZONE] = (struct pollfd){zone_watch(), POLLIN, 0};
    for (int i = 0; i < FD_COUNT; i++) {
        if (n->fds[i].fd < 0) {
            fprintf(stderr, "mars-nightlight: setup failed: %s\n", strerror(errno));
            return 1;
        }
    }

    n->shown = neutral_mired();
    n->must_send = true;
    n->light_on = -1;
    load_settings(n);
    load_override(n);
    n->hold = hold_again(&n->config, &n->place, n->hold, time(NULL));
    save_override(n);
    n->registry = wl_display_get_registry(n->display);
    wl_registry_add_listener(n->registry, &registry_listener, n);
    wl_display_roundtrip(n->display);
    if (!n->ctm_name) {
        fprintf(stderr, "mars-nightlight: the compositor has no hyprland_ctm_control_manager_v1\n");
        return 1;
    }
    refresh(n);

    while (!n->quit && pump_wayland(n)) {
        if (n->fds[FD_LISTEN].revents & POLLIN)
            answer(n);
        if (n->fds[FD_SIGNAL].revents & POLLIN)
            on_signal(n);
        if (n->fds[FD_FRAME].revents & POLLIN) {
            drain(n->fds[FD_FRAME].fd);
            if (n->fading)
                step_fade(n);
        }
        if (n->fds[FD_SCHEDULE].revents & POLLIN) {
            drain(n->fds[FD_SCHEDULE].fd);
            refresh(n);
        }
        if (n->fds[FD_RETRY].revents & POLLIN) {
            drain(n->fds[FD_RETRY].fd);
            if (!n->ctm)
                bind_ctm(n);
        }
        if (n->fds[FD_REDRAW].revents & POLLIN) {
            drain(n->fds[FD_REDRAW].fd);
            end_full_redraws(n);
        }
        if (n->fds[FD_PREVIEW].revents & POLLIN) {
            drain(n->fds[FD_PREVIEW].fd);
            end_preview(n);
        }
        if ((n->fds[FD_ZONE].revents & POLLIN) && zone_changed(n->fds[FD_ZONE].fd))
            reload(n);
    }

    unlink(n->socket_path);
    unlink(n->state_path);
    if (n->ctm) {
        begin_full_redraws(n);
        hyprland_ctm_control_manager_v1_destroy(n->ctm);
        wl_display_roundtrip(n->display);
        nanosleep(&(struct timespec){0, REDRAW_HOLD_NS}, NULL);
    }
    end_full_redraws(n);
    wl_display_disconnect(n->display);
    return 0;
}
