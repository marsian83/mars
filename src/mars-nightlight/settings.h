#ifndef SETTINGS_H
#define SETTINGS_H

#include "nightlight.h"

char *trimmed(char *text);
void load_settings(struct nightlight *n);
bool zone_changed(int fd);
int zone_watch(void);

#endif
