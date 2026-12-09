#ifndef CTM_H
#define CTM_H

#include "nightlight.h"

extern const struct wl_registry_listener registry_listener;

void send_shade(struct nightlight *n);
void bind_ctm(struct nightlight *n);

#endif
