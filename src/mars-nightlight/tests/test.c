#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "schedule.h"
#include "sun.h"
#include "zone.h"

#define MINUTE 60
#define HOUR 3600
#define CET (1 * 60)
#define CEST (2 * 60)
#define IST (5 * 60 + 30)

static int failures;
static int checks;

#define CHECK(condition)                                                                                               \
    do {                                                                                                               \
        checks++;                                                                                                      \
        if (!(condition)) {                                                                                            \
            failures++;                                                                                                \
            fprintf(stderr, "%s:%d: failed: %s\n", __FILE__, __LINE__, #condition);                                \
        }                                                                                                              \
    } while (0)

static time_t wall(int year, int month, int day, int hour, int minute, int offset_minutes) {
    struct tm tm = {.tm_year = year - 1900, .tm_mon = month - 1, .tm_mday = day, .tm_hour = hour, .tm_min = minute};
    return timegm(&tm) - offset_minutes * MINUTE;
}

static void use_zone(const char *zone) {
    setenv("TZ", zone, 1);
    tzset();
}

static bool near(time_t got, time_t want, int minutes) {
    long long gap = (long long)got - (long long)want;
    return gap >= -minutes * MINUTE && gap <= minutes * MINUTE;
}

static void check_sun(struct date d, double lat, double lon, time_t rise, time_t set, int slack) {
    struct sun_day sun = sun_times(d, lat, lon);
    CHECK(sun.kind == SUN_NORMAL);
    CHECK(near(sun.rise, rise, slack));
    CHECK(near(sun.set, set, slack));
    if (!near(sun.rise, rise, slack) || !near(sun.set, set, slack))
        fprintf(stderr, "  %04d-%02d-%02d %.2f,%.2f: rise %+llds set %+llds\n", d.year, d.month, d.day, lat, lon,
                (long long)(sun.rise - rise), (long long)(sun.set - set));
}

static struct config custom(int from_hour, int to_hour) {
    struct config c;
    config_defaults(&c);
    c.mode = MODE_CUSTOM;
    c.from_minute = from_hour * 60;
    c.to_minute = to_hour * 60;
    return c;
}

static const struct place nowhere = {false, 0.0, 0.0};
static const struct hold free_hold = {HOLD_NONE, 0};

static void test_dates(void) {
    CHECK(date_days((struct date){1970, 1, 1}) == 0);
    CHECK(date_days((struct date){2026, 1, 1}) == 20454);
    struct date d = date_add((struct date){2026, 2, 28}, 1);
    CHECK(d.year == 2026 && d.month == 3 && d.day == 1);
    d = date_add((struct date){2028, 2, 28}, 1);
    CHECK(d.month == 2 && d.day == 29);
    d = date_add((struct date){2026, 1, 1}, -1);
    CHECK(d.year == 2025 && d.month == 12 && d.day == 31);
}

static void test_sun(void) {
    check_sun((struct date){2026, 3, 20}, 0.0, 0.0, wall(2026, 3, 20, 6, 4, 0), wall(2026, 3, 20, 18, 11, 0), 2);
    double kolkata_lat = 22 + 32 / 60.0, kolkata_lon = 88 + 22 / 60.0;
    check_sun((struct date){2026, 6, 21}, kolkata_lat, kolkata_lon, wall(2026, 6, 21, 4, 52, IST),
              wall(2026, 6, 21, 18, 23, IST), 2);
    check_sun((struct date){2026, 12, 21}, kolkata_lat, kolkata_lon, wall(2026, 12, 21, 6, 11, IST),
              wall(2026, 12, 21, 16, 57, IST), 2);
    double oslo_lat = 59 + 55 / 60.0, oslo_lon = 10 + 45 / 60.0;
    check_sun((struct date){2026, 6, 21}, oslo_lat, oslo_lon, wall(2026, 6, 21, 3, 53, CEST),
              wall(2026, 6, 21, 22, 43, CEST), 3);
    check_sun((struct date){2026, 12, 21}, oslo_lat, oslo_lon, wall(2026, 12, 21, 9, 18, CET),
              wall(2026, 12, 21, 15, 12, CET), 3);
    CHECK(sun_times((struct date){2026, 6, 21}, 78.0, 16.0).kind == SUN_POLAR_DAY);
    CHECK(sun_times((struct date){2026, 12, 21}, 78.0, 16.0).kind == SUN_POLAR_NIGHT);
}

static void test_polar(void) {
    use_zone("Europe/Berlin");
    struct config c;
    config_defaults(&c);
    c.mode = MODE_SUNSET;
    struct place svalbard = {true, 78.0, 16.0};

    struct plan day = shade_at(&c, &svalbard, free_hold, wall(2026, 6, 21, 12, 0, CEST));
    CHECK(!day.on);
    CHECK(fabs(day.mired - neutral_mired()) < 1e-9);
    CHECK(day.sunset == 0 && day.sunrise == 0);
    CHECK(day.until_is == EDGE_SUNSET && day.until_sun == day.until);
    CHECK(day.until > wall(2026, 8, 15, 0, 0, CEST) && day.until < wall(2026, 9, 1, 0, 0, CEST));
    CHECK(day.next_wake == wall(2026, 6, 22, 0, 0, CEST));

    struct plan night = shade_at(&c, &svalbard, free_hold, wall(2026, 12, 21, 12, 0, CET));
    CHECK(night.on);
    CHECK(fabs(night.mired - 1e6 / c.warmth) < 1e-9);
    CHECK(night.until_is == EDGE_SUNRISE);
    CHECK(night.until > wall(2027, 2, 1, 0, 0, CET) && night.until < wall(2027, 3, 1, 0, 0, CET));
}

static void test_dst_instants(void) {
    use_zone("Europe/Berlin");
    struct date spring = {2026, 3, 29}, autumn = {2026, 10, 25};
    CHECK(local_instant(spring, 2 * 60 + 30) == wall(2026, 3, 29, 3, 30, CEST));
    CHECK(local_instant(spring, 1 * 60 + 30) == wall(2026, 3, 29, 1, 30, CET));
    CHECK(local_instant(autumn, 1 * 60 + 30) == wall(2026, 10, 25, 1, 30, CEST));
    CHECK(local_instant(autumn, 2 * 60 + 30) == wall(2026, 10, 25, 2, 30, CEST));
    CHECK(local_instant(autumn, 3 * 60 + 30) == wall(2026, 10, 25, 3, 30, CET));
    CHECK(local_instant(autumn, 2 * 60 + 30) == wall(2026, 10, 25, 2, 30, CEST));

    struct config c = custom(21, 7);
    struct edge before[2], after[2];
    CHECK(day_edges(&c, &nowhere, (struct date){2026, 3, 28}, before) == 2);
    CHECK(day_edges(&c, &nowhere, spring, after) == 2);
    CHECK(before[1].on && !after[0].on);
    CHECK(after[0].at - before[1].at == 9 * HOUR);
    CHECK(day_edges(&c, &nowhere, (struct date){2026, 10, 24}, before) == 2);
    CHECK(day_edges(&c, &nowhere, autumn, after) == 2);
    CHECK(after[0].at - before[1].at == 11 * HOUR);

    struct plan p = shade_at(&c, &nowhere, free_hold, wall(2026, 3, 29, 3, 15, CEST));
    CHECK(p.on && p.until == wall(2026, 3, 29, 7, 0, CEST) && p.until_is == EDGE_TIME);

    struct config gap = custom(2, 2);
    gap.from_minute = 2 * 60 + 30;
    gap.to_minute = 6 * 60;
    CHECK(day_edges(&gap, &nowhere, spring, after) == 2);
    CHECK(after[0].on && after[0].at == wall(2026, 3, 29, 3, 30, CEST));
}

static void test_schemes(void) {
    use_zone("Europe/Berlin");
    struct config c = custom(21, 7);
    time_t evening = wall(2026, 3, 28, 21, 0, CET);
    time_t morning = wall(2026, 3, 29, 7, 0, CEST);
    struct scheme_period night = scheme_at(&c, &nowhere, evening);
    CHECK(night.night && night.start == evening && night.end == morning);
    struct scheme_period day = scheme_at(&c, &nowhere, morning);
    CHECK(!day.night && day.start == morning && day.end == wall(2026, 3, 29, 21, 0, CEST));
    c = custom(7, 21);
    CHECK(!scheme_at(&c, &nowhere, evening).night);
    CHECK(scheme_at(&c, &nowhere, morning).night);
    c.mode = MODE_SUNSET;
    CHECK(scheme_at(&c, &nowhere, morning).end == 0);
    struct place oslo = {true, 59.92, 10.75};
    struct sun_day sun = sun_times((struct date){2026, 3, 29}, oslo.latitude, oslo.longitude);
    night = scheme_at(&c, &oslo, sun.rise - 1);
    CHECK(night.night && night.end == sun.rise);
    day = scheme_at(&c, &oslo, sun.rise);
    CHECK(!day.night && day.start == sun.rise && day.end == sun.set);
    CHECK(scheme_at(&c, &oslo, sun.set).night);
    struct place svalbard = {true, 78.0, 16.0};
    day = scheme_at(&c, &svalbard, wall(2026, 6, 21, 12, 0, CEST));
    CHECK(!day.night && day.end == wall(2026, 6, 22, 0, 0, CEST));
    CHECK(scheme_at(&c, &svalbard, wall(2026, 12, 21, 12, 0, CET)).night);
}

static long gain_step(double gain) {
    return lround(gain * GAIN_STEPS);
}

static void test_shade(void) {
    use_zone("Europe/Berlin");
    struct config c = custom(21, 7);
    double warm = 1e6 / c.warmth, neutral = neutral_mired();

    struct plan p = shade_at(&c, &nowhere, free_hold, wall(2026, 1, 15, 14, 0, CET));
    CHECK(!p.on && fabs(p.mired - neutral) < 1e-9);
    CHECK(p.next_wake == wall(2026, 1, 15, 21, 0, CET));
    CHECK(p.until == wall(2026, 1, 15, 21, 0, CET) && p.until_is == EDGE_TIME);
    CHECK(p.sunset == 0 && p.sunrise == 0);

    time_t inside = wall(2026, 1, 15, 21, 15, CET);
    p = shade_at(&c, &nowhere, free_hold, inside);
    CHECK(p.on && p.mired > neutral + 1.0 && p.mired < warm - 1.0);
    CHECK(p.next_wake > inside && p.next_wake - inside < 2 * MINUTE);

    p = shade_at(&c, &nowhere, free_hold, wall(2026, 1, 15, 21, 45, CET));
    CHECK(p.on && fabs(p.mired - warm) < 1e-9);
    CHECK(p.next_wake == wall(2026, 1, 16, 7, 0, CET));
    CHECK(p.until == wall(2026, 1, 16, 7, 0, CET));

    p = shade_at(&c, &nowhere, free_hold, wall(2026, 1, 16, 7, 10, CET));
    CHECK(!p.on && p.mired > neutral + 1.0 && p.mired < warm - 1.0);
    p = shade_at(&c, &nowhere, free_hold, wall(2026, 1, 16, 8, 0, CET));
    CHECK(!p.on && fabs(p.mired - neutral) < 1e-9);
    CHECK(p.until == wall(2026, 1, 16, 21, 0, CET));

    struct config same = custom(21, 21);
    p = shade_at(&same, &nowhere, free_hold, wall(2026, 1, 15, 22, 0, CET));
    CHECK(!p.on && p.next_wake == 0 && p.until == 0);

    struct config early = custom(1, 5);
    CHECK(shade_at(&early, &nowhere, free_hold, wall(2026, 1, 15, 3, 0, CET)).on);
    CHECK(!shade_at(&early, &nowhere, free_hold, wall(2026, 1, 15, 6, 0, CET)).on);
    CHECK(!shade_at(&early, &nowhere, free_hold, wall(2026, 1, 15, 23, 0, CET)).on);

    struct config off;
    config_defaults(&off);
    off.mode = MODE_OFF;
    p = shade_at(&off, &nowhere, free_hold, wall(2026, 1, 15, 23, 0, CET));
    CHECK(!p.on && p.next_wake == 0 && p.until == 0);

    struct config sunset_nowhere;
    config_defaults(&sunset_nowhere);
    sunset_nowhere.mode = MODE_SUNSET;
    p = shade_at(&sunset_nowhere, &nowhere, free_hold, wall(2026, 1, 15, 22, 0, CET));
    CHECK(p.on && p.until == wall(2026, 1, 16, 7, 0, CET) && p.until_is == EDGE_TIME);
    sunset_nowhere.from_minute = 20 * 60;
    sunset_nowhere.to_minute = 6 * 60;
    p = shade_at(&sunset_nowhere, &nowhere, free_hold, wall(2026, 1, 15, 20, 45, CET));
    CHECK(p.on && p.until == wall(2026, 1, 16, 6, 0, CET) && p.until_is == EDGE_TIME && p.until_sun == 0);
    CHECK(!shade_at(&sunset_nowhere, &nowhere, free_hold, wall(2026, 1, 16, 6, 45, CET)).on);
    sunset_nowhere.from_minute = 21 * 60;
    sunset_nowhere.to_minute = 7 * 60;

    struct place kolkata = {true, 22 + 32 / 60.0, 88 + 22 / 60.0};
    struct config sunset = sunset_nowhere;
    use_zone("Asia/Kolkata");
    p = shade_at(&sunset, &kolkata, free_hold, wall(2026, 12, 21, 12, 0, IST));
    CHECK(!p.on && p.until_is == EDGE_SUNSET && p.until == p.sunset && p.until_sun == p.sunset);
    CHECK(near(p.sunset, wall(2026, 12, 21, 16, 57, IST), 2));
    CHECK(p.next_wake == p.until);
    p = shade_at(&sunset, &kolkata, free_hold, wall(2026, 12, 21, 22, 0, IST));
    CHECK(p.on && p.until_is == EDGE_SUNRISE);
    CHECK(near(p.until, wall(2026, 12, 22, 6, 11, IST) - RAMP_SECONDS, 3));
    CHECK(p.until_sun == p.until + RAMP_SECONDS);
    CHECK(near(p.sunrise, wall(2026, 12, 21, 6, 11, IST), 3) && p.until_sun - p.sunrise > 23 * HOUR);
    CHECK(p.next_wake == wall(2026, 12, 22, 0, 0, IST));

    struct config custom_here = custom(21, 7);
    p = shade_at(&custom_here, &kolkata, free_hold, wall(2026, 12, 21, 12, 0, IST));
    CHECK(p.sunset == 0 && p.sunrise == 0 && p.until_sun == 0);
    CHECK(p.next_wake == wall(2026, 12, 21, 21, 0, IST));
    p = shade_at(&custom_here, &kolkata, free_hold, wall(2026, 12, 21, 22, 0, IST));
    CHECK(p.next_wake == wall(2026, 12, 22, 7, 0, IST));
    p = shade_at(&sunset, &kolkata, free_hold, wall(2026, 12, 22, 6, 30, IST));
    CHECK(!p.on && fabs(p.mired - neutral) < 1e-9);
    use_zone("Europe/Berlin");

    time_t t = wall(2026, 1, 15, 21, 0, CET);
    double gains[3];
    shade_gains(neutral, gains);
    long last[3] = {gain_step(gains[0]), gain_step(gains[1]), gain_step(gains[2])};
    int steps = 0;
    bool every_step_moves = true;
    while (t < wall(2026, 1, 15, 21, 30, CET) && steps < 2000) {
        p = shade_at(&c, &nowhere, free_hold, t);
        if (!(p.next_wake > t))
            break;
        t = p.next_wake;
        p = shade_at(&c, &nowhere, free_hold, t);
        shade_gains(p.mired, gains);
        long now[3] = {gain_step(gains[0]), gain_step(gains[1]), gain_step(gains[2])};
        every_step_moves = every_step_moves && (t == wall(2026, 1, 15, 21, 30, CET) || now[0] != last[0] || now[1] != last[1] || now[2] != last[2]);
        memcpy(last, now, sizeof now);
        steps++;
    }
    CHECK(t == wall(2026, 1, 15, 21, 30, CET));
    CHECK(every_step_moves);
    CHECK(steps > 40 && steps < 400);
}

static void test_override(void) {
    use_zone("Europe/Berlin");
    struct config c = custom(21, 7);
    double warm = 1e6 / c.warmth, neutral = neutral_mired();

    struct hold on = hold_for(&c, &nowhere, true, wall(2026, 1, 15, 14, 0, CET));
    CHECK(on.kind == HOLD_ON && on.until == wall(2026, 1, 15, 21, 30, CET));
    struct plan p = shade_at(&c, &nowhere, on, wall(2026, 1, 15, 14, 0, CET));
    CHECK(p.on && p.held && fabs(p.mired - warm) < 1e-9);
    CHECK(p.next_wake == on.until);
    CHECK(p.until == wall(2026, 1, 16, 7, 0, CET) && p.until_is == EDGE_TIME);
    p = shade_at(&c, &nowhere, on, wall(2026, 1, 15, 21, 10, CET));
    CHECK(p.on && !p.held && fabs(p.mired - warm) < 1e-9 && p.hold.kind == HOLD_ON);
    CHECK(hold_again(&c, &nowhere, on, wall(2026, 1, 15, 21, 10, CET)).until == on.until);
    p = shade_at(&c, &nowhere, on, on.until);
    CHECK(p.on && p.hold.kind == HOLD_NONE && fabs(p.mired - warm) < 1e-9);

    struct hold off = hold_for(&c, &nowhere, false, wall(2026, 1, 15, 23, 0, CET));
    CHECK(off.kind == HOLD_OFF && off.until == wall(2026, 1, 16, 7, 30, CET));
    p = shade_at(&c, &nowhere, off, wall(2026, 1, 15, 23, 0, CET));
    CHECK(!p.on && p.held && fabs(p.mired - neutral) < 1e-9);
    CHECK(p.until == wall(2026, 1, 16, 21, 0, CET));
    CHECK(hold_for(&c, &nowhere, true, wall(2026, 1, 15, 23, 0, CET)).kind == HOLD_NONE);

    struct hold spring = hold_for(&c, &nowhere, false, wall(2026, 3, 28, 23, 0, CET));
    CHECK(spring.kind == HOLD_OFF && spring.until == wall(2026, 3, 29, 7, 30, CEST));

    struct hold stale = hold_again(&c, &nowhere, off, wall(2026, 1, 16, 22, 0, CET));
    CHECK(stale.kind == HOLD_NONE && stale.until == 0);
    p = shade_at(&c, &nowhere, stale, wall(2026, 1, 16, 22, 0, CET));
    CHECK(p.on && !p.held && fabs(p.mired - warm) < 1e-9);
    CHECK(hold_again(&c, &nowhere, off, off.until).kind == HOLD_NONE);
    CHECK(hold_again(&c, &nowhere, off, off.until - 1).until == off.until);

    struct config later = custom(22, 7);
    struct hold moved = hold_again(&later, &nowhere, on, wall(2026, 1, 15, 15, 0, CET));
    CHECK(moved.kind == HOLD_ON && moved.until == wall(2026, 1, 15, 22, 30, CET));
    struct config earlier = custom(13, 7);
    CHECK(hold_again(&earlier, &nowhere, on, wall(2026, 1, 15, 15, 0, CET)).kind == HOLD_NONE);

    struct config off_mode;
    config_defaults(&off_mode);
    off_mode.mode = MODE_OFF;
    struct hold plain = hold_for(&off_mode, &nowhere, true, wall(2026, 1, 15, 14, 0, CET));
    CHECK(plain.kind == HOLD_ON && plain.until == 0);
    p = shade_at(&off_mode, &nowhere, plain, wall(2026, 2, 1, 14, 0, CET));
    CHECK(p.on && p.held && p.until == 0 && p.next_wake == 0 && p.hold.kind == HOLD_ON);
    CHECK(hold_for(&off_mode, &nowhere, false, wall(2026, 1, 15, 14, 0, CET)).kind == HOLD_NONE);
}

static void test_zone(const char *zoneinfo) {
    double lat = 0, lon = 0;
    CHECK(zone_point(zoneinfo, "Europe/Oslo", &lat, &lon));
    CHECK(fabs(lat - (59 + 55 / 60.0)) < 1e-6 && fabs(lon - 10.75) < 1e-6);
    CHECK(zone_point(zoneinfo, "Atlantic/Reykjavik", &lat, &lon));
    CHECK(fabs(lat - (64 + 9 / 60.0)) < 1e-6 && fabs(lon + (21 + 51 / 60.0)) < 1e-6);
    CHECK(zone_point(zoneinfo, "Asia/Calcutta", &lat, &lon));
    CHECK(fabs(lat - (22 + 32 / 60.0)) < 1e-6 && fabs(lon - (88 + 22 / 60.0)) < 1e-6);
    CHECK(zone_point(zoneinfo, "Test/TwoHops", &lat, &lon));
    CHECK(fabs(lat + (77 + 50 / 60.0)) < 1e-6 && fabs(lon - (166 + 36 / 60.0)) < 1e-6);
    CHECK(zone_point(zoneinfo, "America/New_York", &lat, &lon));
    CHECK(fabs(lat - (40 + 42 / 60.0 + 51 / 3600.0)) < 1e-6 && fabs(lon + (74 + 0 / 60.0 + 23 / 3600.0)) < 1e-6);
    CHECK(zone_point(zoneinfo, "Arctic/Longyearbyen", &lat, &lon));
    CHECK(fabs(lat - 78.0) < 1e-6 && fabs(lon - 16.0) < 1e-6);
    CHECK(!zone_point(zoneinfo, "Iceland", &lat, &lon));
    CHECK(!zone_point(zoneinfo, "UTC", &lat, &lon));
    CHECK(!zone_point(zoneinfo, "Etc/GMT+5", &lat, &lon));

    char zone[64];
    CHECK(zone_from_link("/usr/share/zoneinfo/Europe/Berlin", zone, sizeof zone) && strcmp(zone, "Europe/Berlin") == 0);
    CHECK(zone_from_link("../usr/share/zoneinfo/posix/Asia/Kolkata", zone, sizeof zone) &&
          strcmp(zone, "Asia/Kolkata") == 0);
    CHECK(zone_from_link("/usr/share/zoneinfo/right/UTC", zone, sizeof zone) && strcmp(zone, "UTC") == 0);
    CHECK(!zone_from_link("/etc/somewhere", zone, sizeof zone));
}

static void test_config(void) {
    struct config c;
    config_defaults(&c);
    CHECK(c.mode == MODE_CUSTOM && c.from_minute == 21 * 60 && c.to_minute == 7 * 60 && c.warmth == 3400.0);
    CHECK(!config_place(&c).known);
    CHECK(config_set(&c, "schedule", "sunset") && c.mode == MODE_SUNSET);
    CHECK(!config_set(&c, "schedule", "dusk") && c.mode == MODE_SUNSET);
    CHECK(config_set(&c, "from", "20:15") && c.from_minute == 20 * 60 + 15);
    CHECK(!config_set(&c, "from", "24:00") && !config_set(&c, "to", "07:00x") && !config_set(&c, "to", ""));
    CHECK(c.from_minute == 20 * 60 + 15 && c.to_minute == 7 * 60);
    CHECK(config_set(&c, "warmth", "2700") && c.warmth == 2700.0);
    CHECK(!config_set(&c, "warmth", "900") && !config_set(&c, "warmth", "warm") && c.warmth == 2700.0);
    CHECK(config_set(&c, "latitude", "19.07"));
    CHECK(!config_place(&c).known);
    CHECK(config_set(&c, "longitude", "72.88"));
    struct place p = config_place(&c);
    CHECK(p.known && p.latitude == 19.07 && p.longitude == 72.88);
    CHECK(!config_set(&c, "longitude", "200"));
    CHECK(config_set(&c, "colour", "blue"));
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fputs("usage: mars-nightlight-test ZONEINFO_FIXTURES\n", stderr);
        return 2;
    }
    test_dates();
    test_sun();
    test_polar();
    test_dst_instants();
    test_schemes();
    test_shade();
    test_override();
    test_zone(argv[1]);
    test_config();
    printf("%d checks, %d failed\n", checks, failures);
    return failures ? 1 : 0;
}
