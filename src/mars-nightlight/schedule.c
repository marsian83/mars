#include "schedule.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define DEFAULT_FROM_MINUTE (21 * 60)
#define DEFAULT_TO_MINUTE (7 * 60)
#define DEFAULT_WARMTH 3400.0
#define DAY_MINUTES 1440
#define EDGE_DAYS_BEFORE 2
#define EDGE_DAYS 4
#define FLIP_SCAN_DAYS 370

struct track {
    bool on;
    bool ramping;
    double factor;
    double ramp_from;
    double ramp_to;
    time_t ramp_at;
};

void config_defaults(struct config *c) {
    *c = (struct config){
        .mode = MODE_CUSTOM,
        .from_minute = DEFAULT_FROM_MINUTE,
        .to_minute = DEFAULT_TO_MINUTE,
        .warmth = DEFAULT_WARMTH,
    };
}

static bool parse_minute(const char *value, int *minute) {
    int hour, min, used = 0;
    if (sscanf(value, "%2d:%2d%n", &hour, &min, &used) != 2 || value[used] != '\0' || hour < 0 || hour > 23 ||
        min < 0 || min > 59)
        return false;
    *minute = hour * 60 + min;
    return true;
}

static bool parse_number(const char *value, double low, double high, double *out) {
    char *end = NULL;
    double number = strtod(value, &end);
    if (end == value || *end != '\0' || !(number >= low && number <= high))
        return false;
    *out = number;
    return true;
}

bool config_set(struct config *c, const char *key, const char *value) {
    if (strcmp(key, "schedule") == 0) {
        if (strcmp(value, "off") == 0)
            c->mode = MODE_OFF;
        else if (strcmp(value, "sunset") == 0)
            c->mode = MODE_SUNSET;
        else if (strcmp(value, "custom") == 0)
            c->mode = MODE_CUSTOM;
        else
            return false;
        return true;
    }
    if (strcmp(key, "from") == 0)
        return parse_minute(value, &c->from_minute);
    if (strcmp(key, "to") == 0)
        return parse_minute(value, &c->to_minute);
    if (strcmp(key, "warmth") == 0)
        return parse_number(value, WARMEST_KELVIN, NEUTRAL_KELVIN, &c->warmth);
    if (strcmp(key, "latitude") == 0)
        return c->has_latitude = parse_number(value, -90.0, 90.0, &c->latitude);
    if (strcmp(key, "longitude") == 0)
        return c->has_longitude = parse_number(value, -180.0, 180.0, &c->longitude);
    return true;
}

struct place config_place(const struct config *c) {
    if (c->has_latitude && c->has_longitude)
        return (struct place){true, c->latitude, c->longitude};
    return (struct place){false, 0.0, 0.0};
}

double neutral_mired(void) {
    return 1e6 / NEUTRAL_KELVIN;
}

static double clamp_unit(double v) {
    return v < 0.0 ? 0.0 : v > 1.0 ? 1.0 : v;
}

static void blackbody(double kelvin, double rgb[3]) {
    double t = kelvin / 100.0;
    if (t <= 66.0) {
        rgb[0] = 255.0;
        rgb[1] = 99.4708025861 * log(t) - 161.1195681661;
        rgb[2] = t <= 19.0 ? 0.0 : 138.5177312231 * log(t - 10.0) - 305.0447927307;
    } else {
        rgb[0] = 329.698727446 * pow(t - 60.0, -0.1332047592);
        rgb[1] = 288.1221695283 * pow(t - 60.0, -0.0755148492);
        rgb[2] = 255.0;
    }
    for (int i = 0; i < 3; i++)
        rgb[i] = clamp_unit(rgb[i] / 255.0);
}

void shade_gains(double mired, double gains[3]) {
    double kelvin = 1e6 / mired;
    if (kelvin >= NEUTRAL_KELVIN) {
        gains[0] = gains[1] = gains[2] = 1.0;
        return;
    }
    if (kelvin < WARMEST_KELVIN)
        kelvin = WARMEST_KELVIN;
    double warm[3], white[3];
    blackbody(kelvin, warm);
    blackbody(NEUTRAL_KELVIN, white);
    for (int i = 0; i < 3; i++)
        gains[i] = clamp_unit(warm[i] / white[i]);
}

struct date local_date(time_t t) {
    struct tm local;
    localtime_r(&t, &local);
    return (struct date){local.tm_year + 1900, local.tm_mon + 1, local.tm_mday};
}

static bool shows_wall_time(time_t t, struct date d, int minute_of_day) {
    struct tm back;
    localtime_r(&t, &back);
    return back.tm_year + 1900 == d.year && back.tm_mon + 1 == d.month && back.tm_mday == d.day &&
           back.tm_hour * 60 + back.tm_min == minute_of_day;
}

time_t local_instant(struct date d, int minute_of_day) {
    time_t shown = 0, shifted = 0;
    bool any_shown = false, any_shifted = false;
    for (int dst = 0; dst <= 1; dst++) {
        struct tm tm = {
            .tm_year = d.year - 1900,
            .tm_mon = d.month - 1,
            .tm_mday = d.day,
            .tm_hour = minute_of_day / 60,
            .tm_min = minute_of_day % 60,
            .tm_isdst = dst,
        };
        time_t t = mktime(&tm);
        if (t == (time_t)-1)
            continue;
        if (shows_wall_time(t, d, minute_of_day)) {
            shown = any_shown && shown < t ? shown : t;
            any_shown = true;
        } else {
            shifted = any_shifted && shifted > t ? shifted : t;
            any_shifted = true;
        }
    }
    if (any_shown)
        return shown;
    if (any_shifted)
        return shifted;
    struct tm tm = {.tm_year = d.year - 1900, .tm_mon = d.month - 1, .tm_mday = d.day, .tm_isdst = -1};
    tm.tm_min = minute_of_day;
    return mktime(&tm);
}

int day_edges(const struct config *c, const struct place *p, struct date d, struct edge out[2]) {
    enum mode mode = c->mode;
    int from = c->from_minute, to = c->to_minute;
    if (mode == MODE_SUNSET && !p->known)
        mode = MODE_CUSTOM;
    if (mode == MODE_OFF || (mode == MODE_CUSTOM && from == to))
        return 0;
    if (mode == MODE_CUSTOM) {
        out[0] = (struct edge){local_instant(d, to), false, EDGE_TIME};
        out[1] = (struct edge){local_instant(d, from), true, EDGE_TIME};
    } else {
        struct sun_day sun = sun_times(d, p->latitude, p->longitude);
        if (sun.kind != SUN_NORMAL) {
            out[0] = (struct edge){local_instant(d, 0), sun.kind == SUN_POLAR_NIGHT, EDGE_TIME};
            return 1;
        }
        out[0] = (struct edge){sun.rise - RAMP_SECONDS, false, EDGE_SUNRISE};
        out[1] = (struct edge){sun.set, true, EDGE_SUNSET};
    }
    if (out[1].at < out[0].at) {
        struct edge first = out[1];
        out[1] = out[0];
        out[0] = first;
    }
    return 2;
}

static int collect_edges(const struct config *c, const struct place *p, struct date first, int days,
                         struct edge *out) {
    int n = 0;
    for (int i = 0; i < days; i++)
        n += day_edges(c, p, date_add(first, i), out + n);
    return n;
}

struct scheme_period scheme_at(const struct config *c, const struct place *p, time_t now) {
    struct scheme_period period = {0};
    if (c->mode == MODE_SUNSET && !p->known)
        return period;
    struct edge edges[EDGE_DAYS * 2];
    struct date first = date_add(local_date(now), -EDGE_DAYS_BEFORE);
    int n = collect_edges(c, p, first, EDGE_DAYS, edges);
    for (int i = 0; i < n; i++) {
        time_t at = edges[i].at;
        if (edges[i].kind == EDGE_SUNRISE)
            at += RAMP_SECONDS;
        if (at <= now && at >= period.start) {
            period.start = at;
            period.night = edges[i].on;
        }
        if (at > now && (!period.end || at < period.end))
            period.end = at;
    }
    return period;
}

static double ramp_value(double from, double to, time_t at, time_t t) {
    double progress = (double)(t - at) / RAMP_SECONDS;
    if (progress >= 1.0)
        return to;
    progress = clamp_unit(progress);
    return from + (to - from) * progress * progress * (3.0 - 2.0 * progress);
}

static struct track track_at(const struct edge *edges, int n, time_t t) {
    struct track k = {0};
    if (n == 0)
        return k;
    k.on = !edges[0].on;
    k.factor = k.on ? 1.0 : 0.0;
    bool any = false;
    for (int i = 0; i < n && edges[i].at <= t; i++) {
        double start = any ? ramp_value(k.ramp_from, k.ramp_to, k.ramp_at, edges[i].at) : k.factor;
        k.ramp_from = start;
        k.ramp_to = edges[i].on ? 1.0 : 0.0;
        k.ramp_at = edges[i].at;
        k.on = edges[i].on;
        any = true;
    }
    if (!any)
        return k;
    k.factor = ramp_value(k.ramp_from, k.ramp_to, k.ramp_at, t);
    k.ramping = t < k.ramp_at + RAMP_SECONDS && k.factor != k.ramp_to;
    return k;
}

static double mired_of(const struct config *c, double factor) {
    double neutral = neutral_mired();
    return neutral + factor * (1e6 / c->warmth - neutral);
}

static bool same_steps(double a, double b) {
    double ga[3], gb[3];
    shade_gains(a, ga);
    shade_gains(b, gb);
    for (int i = 0; i < 3; i++)
        if (lround(ga[i] * GAIN_STEPS) != lround(gb[i] * GAIN_STEPS))
            return false;
    return true;
}

static time_t next_gain_change(const struct config *c, const struct track *k, time_t now, time_t end) {
    if (end <= now)
        return now + 1;
    double base = mired_of(c, ramp_value(k->ramp_from, k->ramp_to, k->ramp_at, now));
    if (same_steps(base, mired_of(c, ramp_value(k->ramp_from, k->ramp_to, k->ramp_at, end))))
        return end;
    time_t low = now, high = end;
    while (high - low > 1) {
        time_t middle = low + (high - low) / 2;
        if (same_steps(base, mired_of(c, ramp_value(k->ramp_from, k->ramp_to, k->ramp_at, middle))))
            low = middle;
        else
            high = middle;
    }
    return high;
}

static struct edge next_flip(const struct config *c, const struct place *p, time_t after, bool on) {
    struct date day = date_add(local_date(after), -1);
    for (int i = 0; i < FLIP_SCAN_DAYS; i++, day = date_add(day, 1)) {
        struct edge edges[2];
        int n = day_edges(c, p, day, edges);
        for (int j = 0; j < n; j++)
            if (edges[j].at > after && edges[j].on != on)
                return edges[j];
    }
    return (struct edge){0, on, EDGE_TIME};
}

static time_t earliest(time_t a, time_t b) {
    return a == 0 ? b : b == 0 ? a : a < b ? a : b;
}

struct plan shade_at(const struct config *c, const struct place *p, struct hold hold, time_t now) {
    struct plan out = {0};
    struct date today = local_date(now);
    struct edge edges[EDGE_DAYS * 2];
    int n = collect_edges(c, p, date_add(today, -EDGE_DAYS_BEFORE), EDGE_DAYS, edges);
    struct track k = track_at(edges, n, now);
    time_t next_edge = 0;
    for (int i = 0; i < n && !next_edge; i++)
        if (edges[i].at > now)
            next_edge = edges[i].at;

    bool by_sun = c->mode == MODE_SUNSET && p->known;
    if (by_sun) {
        struct sun_day sun = sun_times(today, p->latitude, p->longitude);
        if (sun.kind == SUN_NORMAL) {
            out.sunset = sun.set;
            out.sunrise = sun.rise;
        }
    }

    if (hold.kind != HOLD_NONE && hold.until && now >= hold.until)
        hold = (struct hold){HOLD_NONE, 0};
    out.hold = hold;

    struct edge flip;
    if (hold.kind != HOLD_NONE) {
        out.on = hold.kind == HOLD_ON;
        out.mired = out.on ? 1e6 / c->warmth : neutral_mired();
        out.held = k.on != out.on;
        out.next_wake = hold.until;
        flip = hold.until ? next_flip(c, p, now > hold.until - RAMP_SECONDS ? now : hold.until - RAMP_SECONDS, out.on)
                          : (struct edge){0, out.on, EDGE_TIME};
    } else {
        out.on = k.on;
        out.mired = mired_of(c, k.factor);
        if (k.ramping) {
            time_t end = k.ramp_at + RAMP_SECONDS;
            out.next_wake = next_gain_change(c, &k, now, next_edge && next_edge < end ? next_edge : end);
        } else {
            out.next_wake = next_edge;
        }
        flip = next_flip(c, p, now, out.on);
    }
    out.until = flip.at;
    out.until_is = flip.kind;
    if (flip.at && flip.kind == EDGE_SUNRISE)
        out.until_sun = flip.at + RAMP_SECONDS;
    else if (flip.at && flip.kind == EDGE_SUNSET)
        out.until_sun = flip.at;

    if (by_sun)
        out.next_wake = earliest(out.next_wake, local_instant(date_add(today, 1), 0));
    return out;
}

struct hold hold_for(const struct config *c, const struct place *p, bool on, time_t now) {
    enum hold_kind kind = on ? HOLD_ON : HOLD_OFF;
    if (c->mode == MODE_OFF)
        return on ? (struct hold){HOLD_ON, 0} : (struct hold){HOLD_NONE, 0};
    struct plan planned = shade_at(c, p, (struct hold){HOLD_NONE, 0}, now);
    if (planned.on == on)
        return (struct hold){HOLD_NONE, 0};
    struct edge agree = next_flip(c, p, now, !on);
    return (struct hold){kind, agree.at ? agree.at + RAMP_SECONDS : 0};
}

struct hold hold_again(const struct config *c, const struct place *p, struct hold hold, time_t now) {
    if (hold.kind == HOLD_NONE || (hold.until && now >= hold.until))
        return (struct hold){HOLD_NONE, 0};
    if (hold.until && now >= hold.until - RAMP_SECONDS && now < hold.until)
        return hold;
    return hold_for(c, p, hold.kind == HOLD_ON, now);
}
