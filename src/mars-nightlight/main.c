#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "daemon.h"
#include "ipc.h"
#include "nightlight.h"
#include "settings.h"

static int scheme_times(struct nightlight *n, const char *window) {
    if (strcmp(window, "sunset") == 0) {
        load_settings(n);
        n->config.mode = MODE_SUNSET;
        if (!n->place.known) {
            puts("no-place");
            return 0;
        }
    } else {
        char morning[6], evening[6];
        config_defaults(&n->config);
        if (sscanf(window, "%5[0-9:]-%5[0-9:]", morning, evening) != 2 ||
            strlen(morning) != 5 || strlen(evening) != 5 || strlen(window) != 11 ||
            !config_set(&n->config, "to", morning) || !config_set(&n->config, "from", evening) ||
            n->config.from_minute == n->config.to_minute)
            return 2;
    }
    struct scheme_period period = scheme_at(&n->config, &n->place, time(NULL));
    printf("%s %lld %lld\n", period.night ? "night" : "day", (long long)period.start, (long long)period.end);
    return 0;
}

static int run_command(struct nightlight *n, const char *request) {
    int fd = connect_to(n->socket_path);
    if (fd < 0) {
        fprintf(stderr, "mars-nightlight: not running (start it with --daemon)\n");
        return 1;
    }
    char line[64];
    int len = snprintf(line, sizeof line, "%s\n", request);
    char reply[16] = {0};
    bool ok = len < (int)sizeof line && write(fd, line, len) == len && read(fd, reply, sizeof reply - 1) > 0;
    close(fd);
    if (!ok) {
        fprintf(stderr, "mars-nightlight: no answer\n");
        return 1;
    }
    fputs(reply, stdout);
    return 0;
}

static void usage(void) {
    fputs("usage: mars-nightlight --daemon | on | off | toggle | status | reload | preview KELVIN\n", stderr);
}

static void state_file(char *path, size_t size, const char *variable, const char *fallback, const char *name) {
    const char *base = getenv(variable);
    if (base && *base)
        snprintf(path, size, "%s/mars/%s", base, name);
    else
        snprintf(path, size, "%s/%s/mars/%s", getenv("HOME"), fallback, name);
}

int main(int argc, char **argv) {
    signal(SIGPIPE, SIG_IGN);
    if (argc < 2 || argc > 3) {
        usage();
        return 2;
    }
    static struct nightlight n;
    state_file(n.config_path, sizeof n.config_path, "XDG_STATE_HOME", ".local/state", "nightlight.conf");
    if (argc == 3 && strcmp(argv[1], "--scheme-times") == 0)
        return scheme_times(&n, argv[2]);
    const char *runtime = getenv("XDG_RUNTIME_DIR");
    if (!runtime || !*runtime) {
        fputs("mars-nightlight: XDG_RUNTIME_DIR is not set\n", stderr);
        return 1;
    }
    snprintf(n.socket_path, sizeof n.socket_path, "%s/mars-nightlight.sock", runtime);
    snprintf(n.state_path, sizeof n.state_path, "%s/mars-nightlight.state", runtime);
    const char *instance = getenv("HYPRLAND_INSTANCE_SIGNATURE");
    if (instance && *instance)
        snprintf(n.hypr_socket, sizeof n.hypr_socket, "%s/hypr/%s/.socket.sock", runtime, instance);
    state_file(n.override_path, sizeof n.override_path, "XDG_STATE_HOME", ".local/state", "nightlight-override");

    if (argc == 2 && strcmp(argv[1], "--daemon") == 0)
        return run_daemon(&n);
    if (argc == 3 && strcmp(argv[1], "preview") == 0) {
        char request[48];
        snprintf(request, sizeof request, "preview %.15s", argv[2]);
        return run_command(&n, request);
    }
    const char *words[] = {"on", "off", "toggle", "status", "reload"};
    for (size_t i = 0; argc == 2 && i < sizeof words / sizeof *words; i++)
        if (strcmp(argv[1], words[i]) == 0)
            return run_command(&n, words[i]);
    usage();
    return 2;
}
