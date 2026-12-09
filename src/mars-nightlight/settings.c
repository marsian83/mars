#include <limits.h>
#include <stdio.h>
#include <string.h>
#include <sys/inotify.h>
#include <unistd.h>

#include "nightlight.h"
#include "settings.h"
#include "zone.h"

#define ZONEINFO_DIR "/usr/share/zoneinfo"
#define LOCALTIME_DIR "/etc"
#define LOCALTIME_NAME "localtime"

char *trimmed(char *text) {
    text += strspn(text, " \t");
    size_t len = strlen(text);
    while (len > 0 && strchr(" \t\r\n", text[len - 1]))
        text[--len] = '\0';
    return text;
}

static bool zone_place(struct place *place) {
    char target[PATH_MAX], zone[256];
    ssize_t len = readlink(LOCALTIME_DIR "/" LOCALTIME_NAME, target, sizeof target - 1);
    if (len <= 0)
        return false;
    target[len] = '\0';
    if (!zone_from_link(target, zone, sizeof zone) ||
        !zone_point(ZONEINFO_DIR, zone, &place->latitude, &place->longitude))
        return false;
    place->known = true;
    return true;
}

void load_settings(struct nightlight *n) {
    config_defaults(&n->config);
    FILE *f = fopen(n->config_path, "r");
    if (f) {
        char line[256];
        int number = 0;
        while (fgets(line, sizeof line, f)) {
            number++;
            char *start = trimmed(line);
            if (*start == '#' || *start == '\0')
                continue;
            char *equals = strchr(start, '=');
            if (equals)
                *equals = '\0';
            if (!equals || !config_set(&n->config, trimmed(start), trimmed(equals + 1)))
                fprintf(stderr, "mars-nightlight: %s:%d: bad line, using the default\n", n->config_path, number);
        }
        fclose(f);
    }
    n->place = config_place(&n->config);
    if (!n->place.known && !zone_place(&n->place))
        n->place = (struct place){false, 0.0, 0.0};
}

bool zone_changed(int fd) {
    char buffer[4096] __attribute__((aligned(__alignof__(struct inotify_event))));
    bool changed = false;
    ssize_t got;
    while ((got = read(fd, buffer, sizeof buffer)) > 0) {
        for (char *at = buffer; at < buffer + got;) {
            const struct inotify_event *event = (const struct inotify_event *)at;
            changed = changed || (event->len && strcmp(event->name, LOCALTIME_NAME) == 0);
            at += sizeof *event + event->len;
        }
    }
    return changed;
}

int zone_watch(void) {
    int fd = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    if (fd >= 0 && inotify_add_watch(fd, LOCALTIME_DIR, IN_CREATE | IN_MOVED_TO | IN_DELETE | IN_CLOSE_WRITE) < 0) {
        close(fd);
        return -1;
    }
    return fd;
}
