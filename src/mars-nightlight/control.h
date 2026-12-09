#ifndef CONTROL_H
#define CONTROL_H

#include "nightlight.h"

void refresh(struct nightlight *n);
void reload(struct nightlight *n);
void set_wanted(struct nightlight *n, bool on);
void show_preview(struct nightlight *n, double kelvin);
void end_preview(struct nightlight *n);

#endif
