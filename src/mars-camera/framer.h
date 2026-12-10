#ifndef MARS_CAMERA_FRAMER_H
#define MARS_CAMERA_FRAMER_H

#include <stdbool.h>

#include <gst/gst.h>

typedef void (*framer_said)(const char *word, const char *detail);

struct framer;

void framer_sight_size(int work_width, int work_height, int *width, int *height);
struct framer *framer_new(const char *camera, int work_width, int work_height, double zoom_most, framer_said tell);
void framer_attach(struct framer *f, GstElement *pipeline);
void framer_switch(struct framer *f, bool on);
void framer_broken(struct framer *f, const char *why);
void framer_free(struct framer *f);

#endif
