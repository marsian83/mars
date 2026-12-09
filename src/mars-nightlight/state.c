#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "nightlight.h"
#include "settings.h"
#include "state.h"

static void make_parent(const char *path) {
    char dir[512];
    snprintf(dir, sizeof dir, "%s", path);
    char *slash = strrchr(dir, '/');
    if (slash) {
        *slash = '\0';
        mkdir(dir, 0755);
    }
}

static bool write_atomically(const char *path, const char *text) {
    char partial[600];
    snprintf(partial, sizeof partial, "%s.new", path);
    FILE *f = fopen(partial, "w");
    if (!f)
        return false;
    fputs(text, f);
    if (fclose(f) == 0 && rename(partial, path) == 0)
        return true;
    unlink(partial);
    return false;
}

void save_override(const struct nightlight *n) {
    if (n->hold.kind == HOLD_NONE) {
        unlink(n->override_path);
        return;
    }
    make_parent(n->override_path);
    char line[64];
    snprintf(line, sizeof line, "%s %lld\n", n->hold.kind == HOLD_ON ? "on" : "off", (long long)n->hold.until);
    write_atomically(n->override_path, line);
}

void load_override(struct nightlight *n) {
    n->hold = (struct hold){HOLD_NONE, 0};
    FILE *f = fopen(n->override_path, "r");
    if (!f)
        return;
    char line[64] = {0}, word[4] = {0};
    long long until = 0;
    int used = 0;
    bool kept = fgets(line, sizeof line, f) && sscanf(line, "%3s %lld%n", word, &until, &used) == 2 &&
                *trimmed(line + used) == '\0' && until >= 0 &&
                (strcmp(word, "on") == 0 || strcmp(word, "off") == 0);
    fclose(f);
    if (!kept) {
        unlink(n->override_path);
        return;
    }
    n->hold = (struct hold){strcmp(word, "on") == 0 ? HOLD_ON : HOLD_OFF, (time_t)until};
}

static const char *until_word(const struct plan *p) {
    if (p->until == 0)
        return "none";
    switch (p->until_is) {
    case EDGE_SUNSET:
        return "sunset";
    case EDGE_SUNRISE:
        return "sunrise";
    default:
        return "time";
    }
}

void write_state(struct nightlight *n, const struct plan *p) {
    char line[sizeof n->state_line];
    snprintf(line, sizeof line,
             "on=%d until=%lld until_is=%s until_sun=%lld held=%d sunset=%lld sunrise=%lld place=%d\n", p->on,
             (long long)p->until, until_word(p), (long long)p->until_sun, p->held, (long long)p->sunset,
             (long long)p->sunrise, n->place.known);
    if (strcmp(line, n->state_line) == 0)
        return;
    if (write_atomically(n->state_path, line))
        snprintf(n->state_line, sizeof n->state_line, "%s", line);
}
