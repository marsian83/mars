#include <stddef.h>
#include "framing.h"

#include <math.h>

#define FACE_JOINS_AFTER 1.0
#define FACE_KEPT_FOR 2.0
#define LOST_HELD_FOR 3.0
#define BACKGROUND_SHARE 0.4
#define SAME_FACE_REACH 4.0
#define ROOM_BESIDE 1.0
#define ROOM_ABOVE 0.6
#define ROOM_BELOW 1.4
#define TIGHT_BESIDE 0.5
#define TIGHT_ABOVE 0.35
#define TIGHT_BELOW 0.6
#define COMFORT_INSET 0.15
#define ZOOM_COMFORT 1.2
#define AGREE_SHIFT 0.15
#define AGREE_ZOOM 1.15
#define PAN_SECONDS_LEAST 1.0
#define PAN_SECONDS_MOST 1.5
#define PAN_FAR 0.5
#define PAN_SPEED_MOST 0.5
#define ZOOM_SLOWER 1.3
#define ZOOM_SPEED_MOST 0.4
#define DRIFT_SLOWER 3.0
#define EASE_PEAK 1.5
#define MONOTONE_MOST 3.0
#define LOOK_CALM 0.5
#define LOOK_BUSY 0.25
#define FULL_ZOOM 1.0
#define WHOLE_ZOOM_SLACK 1e-3
#define HELD_SLACK 1e-9
#define TURN_HALVINGS 8

struct box {
	double left;
	double top;
	double right;
	double bottom;
};

static const struct view full_view = { .x = 0.5, .y = 0.5, .zoom = FULL_ZOOM };

static double clamp(double value, double least, double most)
{
	return value < least ? least : value > most ? most : value;
}

double framing_room(int capture_width, int capture_height, int width, int height)
{
	if (width <= 0 || height <= 0)
		return 1;
	double room = fmin((double)capture_width / width, (double)capture_height / height);
	return clamp(room, 1, FRAMING_ROOM_MOST);
}

double framing_zoom_most(double room)
{
	return fmax(room, FRAMING_LEAST_ZOOM);
}

int framing_even(double value)
{
	return 2 * (int)lround(value / 2);
}

struct crop framing_crop(struct view view, int width, int height)
{
	int most_width = width & ~1, most_height = height & ~1;
	int shown_width = (int)clamp(framing_even(width / view.zoom), 2, most_width);
	int shown_height = (int)clamp(framing_even(height / view.zoom), 2, most_height);
	return (struct crop){
		.left = (int)clamp(framing_even(view.x * width - shown_width / 2.0), 0, most_width - shown_width),
		.top = (int)clamp(framing_even(view.y * height - shown_height / 2.0), 0, most_height - shown_height),
		.width = shown_width,
		.height = shown_height,
	};
}

double framing_glide_at(const struct glide *g, double now, double *velocity)
{
	double t = g->seconds > 0 ? (now - g->start) / g->seconds : 1;
	if (t >= 1) {
		if (velocity)
			*velocity = 0;
		return g->to;
	}
	t = fmax(t, 0);
	double t2 = t * t, t3 = t2 * t;
	double lean = g->seconds * g->velocity;
	if (velocity)
		*velocity = ((6 * t2 - 6 * t) * g->from + (3 * t2 - 4 * t + 1) * lean + (6 * t - 6 * t2) * g->to) / g->seconds;
	return (2 * t3 - 3 * t2 + 1) * g->from + (t3 - 2 * t2 + t) * lean + (3 * t2 - 2 * t3) * g->to;
}

static double turn_excursion(double share)
{
	double t = -share / (6 - 3 * share);
	return -(3 * t * t - 2 * t * t * t + share * t * (1 - t) * (1 - t));
}

static double turned_share(double share, double delta, double room)
{
	for (int i = 0; i < TURN_HALVINGS; i++, share /= 2)
		if (turn_excursion(share) * fabs(delta) <= room)
			return share;
	return 0;
}

void framing_glide_to(struct glide *g, double now, double from, double velocity, double to, double seconds)
{
	double delta = to - from;
	double share = delta != 0 && seconds > 0 ? fmin(velocity * seconds / delta, MONOTONE_MOST) : 0;
	if (share < 0) {
		double ahead = g->to - from;
		share = turned_share(share, delta, ahead * velocity > 0 ? fabs(ahead) : 0);
	}
	double carried = delta != 0 && seconds > 0 ? share * delta / seconds : 0;
	*g = (struct glide){ .from = from, .to = to, .velocity = carried, .start = now, .seconds = seconds };
}

static void glide_rest(struct glide *g, double at)
{
	*g = (struct glide){ .from = at, .to = at };
}

void framing_start(struct framing *f, double zoom_most)
{
	*f = (struct framing){ .zoom_most = fmax(zoom_most, FULL_ZOOM), .subject_seen = -1, .goal = full_view };
	glide_rest(&f->x, full_view.x);
	glide_rest(&f->y, full_view.y);
	glide_rest(&f->zoom, log(FULL_ZOOM));
}

static double pan_seconds(double distance)
{
	double eased = PAN_SECONDS_LEAST + (PAN_SECONDS_MOST - PAN_SECONDS_LEAST) * fmin(distance / PAN_FAR, 1);
	return fmax(eased, EASE_PEAK * distance / PAN_SPEED_MOST);
}

static double shown_velocity(const struct glide *g, double now, double shown)
{
	double velocity;
	double at = framing_glide_at(g, now, &velocity);
	return fabs(at - shown) <= HELD_SLACK ? velocity : 0;
}

static void head_to(struct framing *f, double now, struct view to, double slower)
{
	struct view shown = framing_view(f, now);
	double shown_zoom = log(shown.zoom);
	double x_velocity = shown_velocity(&f->x, now, shown.x), y_velocity = shown_velocity(&f->y, now, shown.y);
	double zoom_velocity = shown_velocity(&f->zoom, now, shown_zoom);
	double pan = slower * pan_seconds(hypot(to.x - shown.x, to.y - shown.y));
	double zoom = fmax(pan * ZOOM_SLOWER, slower * EASE_PEAK * fabs(log(to.zoom) - shown_zoom) / ZOOM_SPEED_MOST);
	framing_glide_to(&f->x, now, shown.x, x_velocity, to.x, pan);
	framing_glide_to(&f->y, now, shown.y, y_velocity, to.y, pan);
	framing_glide_to(&f->zoom, now, shown_zoom, zoom_velocity, log(to.zoom), zoom);
	f->goal = to;
}

static struct view held_inside(struct view view)
{
	double half = 0.5 / view.zoom;
	view.x = clamp(view.x, half, 1 - half);
	view.y = clamp(view.y, half, 1 - half);
	return view;
}

struct view framing_view(const struct framing *f, double now)
{
	struct view view = {
		.x = framing_glide_at(&f->x, now, NULL),
		.y = framing_glide_at(&f->y, now, NULL),
		.zoom = clamp(exp(framing_glide_at(&f->zoom, now, NULL)), FULL_ZOOM, f->zoom_most),
	};
	return held_inside(view);
}

bool framing_moving(const struct framing *f, double now)
{
	return now < f->x.start + f->x.seconds || now < f->y.start + f->y.seconds ||
	       now < f->zoom.start + f->zoom.seconds;
}

static bool whole(struct view view)
{
	return view.zoom <= FULL_ZOOM + WHOLE_ZOOM_SLACK;
}

double framing_next_look(const struct framing *f, double now)
{
	bool refinding = f->on && !f->found && !whole(f->goal);
	return framing_moving(f, now) || refinding ? LOOK_BUSY : LOOK_CALM;
}

void framing_switch(struct framing *f, double now, bool on)
{
	if (f->on == on)
		return;
	f->on = on;
	f->found = false;
	f->track_count = 0;
	f->proposed = false;
	f->subject_seen = -1;
	if (!on && !whole(f->goal))
		head_to(f, now, full_view, 1);
}

static double centre_x(const struct face *face)
{
	return face->x + face->width / 2;
}

static double centre_y(const struct face *face)
{
	return face->y + face->height / 2;
}

static int nearest_track(const struct framing *f, const struct face *face, const bool *taken)
{
	int nearest = -1;
	double best = SAME_FACE_REACH;
	for (int i = 0; i < f->track_count; i++) {
		const struct face *known = &f->tracks[i].face;
		if (taken[i] || known->width <= 0 || known->height <= 0)
			continue;
		double apart = hypot((centre_x(face) - centre_x(known)) / known->width,
				     (centre_y(face) - centre_y(known)) / known->height);
		if (apart < best) {
			best = apart;
			nearest = i;
		}
	}
	return nearest;
}

static void follow_tracks(struct framing *f, double now, const struct face *faces, int count)
{
	bool taken[FRAMING_TRACKS_MOST] = { false };
	for (int i = 0; i < count; i++) {
		int match = nearest_track(f, &faces[i], taken);
		if (match >= 0) {
			taken[match] = true;
			f->tracks[match].face = faces[i];
			f->tracks[match].last_seen = now;
		} else if (f->track_count < FRAMING_TRACKS_MOST) {
			f->tracks[f->track_count++] = (struct track){ .face = faces[i], .first_seen = now, .last_seen = now };
		}
	}
	int kept = 0;
	for (int i = 0; i < f->track_count; i++)
		if (now - f->tracks[i].last_seen <= FACE_KEPT_FOR)
			f->tracks[kept++] = f->tracks[i];
	f->track_count = kept;
}

static bool joined(const struct track *t, double now)
{
	return now - t->first_seen >= FACE_JOINS_AFTER;
}

static bool subject_box(const struct framing *f, double now, struct box *box, struct face *largest)
{
	double tallest = 0;
	for (int i = 0; i < f->track_count; i++)
		if (joined(&f->tracks[i], now))
			tallest = fmax(tallest, f->tracks[i].face.height);
	bool any = false;
	for (int i = 0; i < f->track_count; i++) {
		const struct face *face = &f->tracks[i].face;
		if (!joined(&f->tracks[i], now) || face->height < BACKGROUND_SHARE * tallest)
			continue;
		struct box own = { face->x, face->y, face->x + face->width, face->y + face->height };
		if (!any) {
			*box = own;
			*largest = *face;
		} else {
			box->left = fmin(box->left, own.left);
			box->top = fmin(box->top, own.top);
			box->right = fmax(box->right, own.right);
			box->bottom = fmax(box->bottom, own.bottom);
			if (face->height > largest->height)
				*largest = *face;
		}
		any = true;
	}
	return any;
}

static double last_sighting(const struct framing *f, double now)
{
	double seen = f->subject_seen;
	for (int i = 0; i < f->track_count; i++)
		if (joined(&f->tracks[i], now) && f->tracks[i].last_seen > seen)
			seen = f->tracks[i].last_seen;
	return seen;
}

static bool seen_now(const struct framing *f, double now)
{
	for (int i = 0; i < f->track_count; i++)
		if (joined(&f->tracks[i], now) && f->tracks[i].last_seen == now)
			return true;
	return false;
}

static struct box with_room(struct box faces, struct face unit, double beside, double above, double below)
{
	return (struct box){
		.left = faces.left - beside * unit.width,
		.right = faces.right + beside * unit.width,
		.top = faces.top - above * unit.height,
		.bottom = faces.bottom + below * unit.height,
	};
}

static double zoom_holding(const struct framing *f, struct box box)
{
	double span = fmax(box.right - box.left, box.bottom - box.top);
	return span > 0 ? 1 / span : f->zoom_most;
}

static double zoom_to_centre(double x)
{
	double side = fmin(x, 1 - x);
	return side > 0 ? 0.5 / side : FRAMING_LEAST_ZOOM;
}

static double centring_zoom(const struct framing *f, struct box faces, struct box tight)
{
	double zoom = fmin(zoom_holding(f, tight), FRAMING_LEAST_ZOOM);
	return whole(f->goal) ? fmin(zoom, zoom_to_centre((faces.left + faces.right) / 2)) : zoom;
}

static struct view view_around(const struct framing *f, struct box faces, struct face unit)
{
	struct box room = with_room(faces, unit, ROOM_BESIDE, ROOM_ABOVE, ROOM_BELOW);
	struct box tight = with_room(faces, unit, TIGHT_BESIDE, TIGHT_ABOVE, TIGHT_BELOW);
	double zoom = zoom_holding(f, room), centring = centring_zoom(f, faces, tight);
	if (centring > zoom) {
		zoom = centring;
		room = tight;
	}
	if (zoom < (whole(f->goal) ? FRAMING_LEAST_ZOOM : FRAMING_LEAVE_ZOOM))
		return full_view;
	struct view view = {
		.x = (room.left + room.right) / 2,
		.y = (room.top + room.bottom) / 2,
		.zoom = fmin(zoom, f->zoom_most),
	};
	return held_inside(view);
}

static bool agree(struct view a, struct view b)
{
	double reach = AGREE_SHIFT / fmax(a.zoom, b.zoom);
	double zooms = a.zoom > b.zoom ? a.zoom / b.zoom : b.zoom / a.zoom;
	return fabs(a.x - b.x) <= reach && fabs(a.y - b.y) <= reach && zooms <= AGREE_ZOOM;
}

static bool comfortable(struct view goal, struct view wanted, struct box faces)
{
	if (agree(goal, wanted))
		return true;
	double zooms = goal.zoom > wanted.zoom ? goal.zoom / wanted.zoom : wanted.zoom / goal.zoom;
	if (zooms > ZOOM_COMFORT)
		return false;
	double half = 0.5 / goal.zoom, inset = 2 * half * COMFORT_INSET;
	return faces.left >= goal.x - half + inset && faces.right <= goal.x + half - inset &&
	       faces.top >= goal.y - half + inset && faces.bottom <= goal.y + half - inset;
}

static void consider(struct framing *f, double now, struct view wanted, struct box faces)
{
	if (comfortable(f->goal, wanted, faces)) {
		f->proposed = false;
		return;
	}
	if (f->proposed && agree(f->proposal, wanted)) {
		f->proposed = false;
		head_to(f, now, wanted, 1);
		return;
	}
	f->proposal = wanted;
	f->proposed = true;
}

void framing_saw(struct framing *f, double now, const struct face *faces, int count)
{
	if (!f->on)
		return;
	follow_tracks(f, now, faces, count);
	f->subject_seen = last_sighting(f, now);
	f->found = seen_now(f, now);
	struct box box;
	struct face unit;
	if (subject_box(f, now, &box, &unit)) {
		consider(f, now, view_around(f, box, unit), box);
		return;
	}
	f->proposed = false;
	if (f->subject_seen < 0 || now - f->subject_seen < LOST_HELD_FOR || whole(f->goal))
		return;
	head_to(f, now, full_view, DRIFT_SLOWER);
}
