#ifndef MARS_NIGHTLIGHT_SCHEDULE_H
#define MARS_NIGHTLIGHT_SCHEDULE_H

#include <stdbool.h>
#include <time.h>

#include "sun.h"

#define NEUTRAL_KELVIN 6500.0
#define WARMEST_KELVIN 1000.0
#define RAMP_SECONDS 1800
#define GAIN_STEPS 256.0

enum mode { MODE_OFF, MODE_SUNSET, MODE_CUSTOM };

struct config {
    enum mode mode;
    int from_minute;
    int to_minute;
    double warmth;
    bool has_latitude;
    bool has_longitude;
    double latitude;
    double longitude;
};

struct place {
    bool known;
    double latitude;
    double longitude;
};

enum edge_kind { EDGE_TIME, EDGE_SUNSET, EDGE_SUNRISE };

struct edge {
    time_t at;
    bool on;
    enum edge_kind kind;
};

struct scheme_period {
    bool night;
    time_t start;
    time_t end;
};

enum hold_kind { HOLD_NONE, HOLD_ON, HOLD_OFF };

struct hold {
    enum hold_kind kind;
    time_t until;
};

struct plan {
    double mired;
    bool on;
    bool held;
    time_t next_wake;
    time_t until;
    enum edge_kind until_is;
    time_t until_sun;
    time_t sunset;
    time_t sunrise;
    struct hold hold;
};

void config_defaults(struct config *c);
bool config_set(struct config *c, const char *key, const char *value);
struct place config_place(const struct config *c);

double neutral_mired(void);
void shade_gains(double mired, double gains[3]);
time_t local_instant(struct date d, int minute_of_day);
struct date local_date(time_t t);

int day_edges(const struct config *c, const struct place *p, struct date d, struct edge out[2]);
struct scheme_period scheme_at(const struct config *c, const struct place *p, time_t now);
struct plan shade_at(const struct config *c, const struct place *p, struct hold hold, time_t now);
struct hold hold_for(const struct config *c, const struct place *p, bool on, time_t now);
struct hold hold_again(const struct config *c, const struct place *p, struct hold hold, time_t now);

#endif
