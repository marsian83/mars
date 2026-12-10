#ifndef MARS_CAMERA_FRAMING_H
#define MARS_CAMERA_FRAMING_H

#include <stdbool.h>

#define FRAMING_TRACKS_MOST 8
#define FRAMING_LEAST_ZOOM 1.3
#define FRAMING_LEAVE_ZOOM 1.15
#define FRAMING_ROOM_MOST 2.0

struct face {
	double x;
	double y;
	double width;
	double height;
	double score;
};

struct view {
	double x;
	double y;
	double zoom;
};

struct glide {
	double from;
	double to;
	double velocity;
	double start;
	double seconds;
};

struct crop {
	int left;
	int top;
	int width;
	int height;
};

struct track {
	struct face face;
	double first_seen;
	double last_seen;
};

struct framing {
	double zoom_most;
	bool on;
	bool found;
	struct track tracks[FRAMING_TRACKS_MOST];
	int track_count;
	double subject_seen;
	struct view goal;
	bool proposed;
	struct view proposal;
	struct glide x;
	struct glide y;
	struct glide zoom;
};

double framing_room(int capture_width, int capture_height, int width, int height);
double framing_zoom_most(double room);
void framing_start(struct framing *f, double zoom_most);
void framing_switch(struct framing *f, double now, bool on);
void framing_saw(struct framing *f, double now, const struct face *faces, int count);
struct view framing_view(const struct framing *f, double now);
bool framing_moving(const struct framing *f, double now);
double framing_next_look(const struct framing *f, double now);
int framing_even(double value);
struct crop framing_crop(struct view view, int width, int height);
double framing_glide_at(const struct glide *g, double now, double *velocity);
void framing_glide_to(struct glide *g, double now, double from, double velocity, double to, double seconds);

#endif
