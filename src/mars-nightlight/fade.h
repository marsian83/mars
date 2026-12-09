#ifndef FADE_H
#define FADE_H

#include "nightlight.h"

void move_to(struct nightlight *n, double target);
void step_fade(struct nightlight *n);

#endif
