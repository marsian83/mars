#ifndef STATE_H
#define STATE_H

#include "nightlight.h"

void save_override(const struct nightlight *n);
void load_override(struct nightlight *n);
void write_state(struct nightlight *n, const struct plan *p);

#endif
