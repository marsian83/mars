#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "faces.h"
#include "framing.h"

#define LOOK 0.5
#define TICK 0.01
#define FACE_SHAPE 0.45
#define SETTLED 1e-6
#define SPEED_JUMP_MOST 0.05

static int failures;

#define CHECK(what)                                                                          \
	do {                                                                                 \
		if (!(what)) {                                                               \
			fprintf(stderr, "%s:%d: %s: not true: %s\n", __FILE__, __LINE__, __func__, #what); \
			failures++;                                                          \
		}                                                                            \
	} while (0)

static struct face face_at(double x, double y, double height)
{
	double width = FACE_SHAPE * height;
	return (struct face){ .x = x - width / 2, .y = y - height / 2, .width = width, .height = height, .score = 0.9 };
}

static double look_for(struct framing *f, double from, double until, const struct face *faces, int count)
{
	double now = from;
	for (; now < until - SETTLED; now += LOOK)
		framing_saw(f, now, faces, count);
	return now;
}

static struct framing framed_on(double zoom_most)
{
	struct framing f;
	framing_start(&f, zoom_most);
	framing_switch(&f, 0, true);
	return f;
}

static double done_at(const struct framing *f)
{
	return fmax(fmax(f->x.start + f->x.seconds, f->y.start + f->y.seconds), f->zoom.start + f->zoom.seconds);
}

static void a_face_counts_after_a_second_and_two_agreeing_looks(void)
{
	struct framing f = framed_on(FRAMING_LEAST_ZOOM);
	struct face face = face_at(0.5, 0.4, 0.25);
	framing_saw(&f, 0, &face, 1);
	framing_saw(&f, 0.5, &face, 1);
	CHECK(f.goal.zoom == 1);
	framing_saw(&f, 1.0, &face, 1);
	CHECK(f.goal.zoom == 1);
	CHECK(f.proposed);
	framing_saw(&f, 1.5, &face, 1);
	CHECK(f.goal.zoom > 1);
	CHECK(f.goal.zoom <= FRAMING_LEAST_ZOOM);
	CHECK(framing_moving(&f, 1.6));
}

static double settle_on(struct framing *f, struct face face)
{
	double now = look_for(f, 0, 2.0, &face, 1);
	return look_for(f, now, done_at(f) + LOOK, &face, 1);
}

static void small_moves_inside_the_comfort_zone_move_nothing(void)
{
	struct framing f = framed_on(2.0);
	struct face face = face_at(0.5, 0.4, 0.2);
	double now = settle_on(&f, face);
	struct view settled = f.goal;
	CHECK(settled.zoom > 1);
	for (int i = 0; i < 6; i++) {
		struct face nudged = face_at(0.5 + (i % 2 ? 0.02 : -0.02), 0.41, 0.2);
		framing_saw(&f, now, &nudged, 1);
		now += LOOK;
	}
	CHECK(memcmp(&f.goal, &settled, sizeof(settled)) == 0);
	CHECK(!framing_moving(&f, now));
}

static void leaving_the_comfort_zone_moves_after_two_agreeing_looks(void)
{
	struct framing f = framed_on(2.0);
	double now = settle_on(&f, face_at(0.5, 0.4, 0.2));
	struct view settled = f.goal;
	double x = 0.5;
	bool moved = false;
	while (x < 0.75 && !moved) {
		x += 0.05;
		struct face face = face_at(x, 0.4, 0.2);
		framing_saw(&f, now, &face, 1);
		now += LOOK;
		moved = f.goal.x != settled.x;
	}
	CHECK(moved);
	CHECK(f.goal.x > settled.x);
}

static void a_look_the_next_one_doesnt_confirm_moves_nothing(void)
{
	struct framing f = framed_on(2.0);
	double now = settle_on(&f, face_at(0.5, 0.4, 0.2));
	struct view settled = f.goal;
	struct face right = face_at(0.74, 0.4, 0.2), centre = face_at(0.5, 0.4, 0.2);
	for (int i = 0; i < 4; i++)
		framing_saw(&f, now + i * LOOK, i % 2 ? &centre : &right, 1);
	CHECK(memcmp(&f.goal, &settled, sizeof(settled)) == 0);
	framing_saw(&f, now + 4 * LOOK, &right, 1);
	framing_saw(&f, now + 5 * LOOK, &right, 1);
	CHECK(f.goal.x > settled.x);
}

static void a_move_never_overshoots_even_when_turned_around(void)
{
	struct framing f = framed_on(2.0);
	double now = settle_on(&f, face_at(0.35, 0.4, 0.15));
	double start = framing_view(&f, now).x;
	struct face right = face_at(0.55, 0.4, 0.15), left = face_at(0.4, 0.4, 0.15);
	framing_saw(&f, now, &right, 1);
	framing_saw(&f, now + LOOK, &right, 1);
	double first_goal = f.goal.x, first_move = now + LOOK;
	CHECK(first_goal > start);
	framing_saw(&f, now + 2 * LOOK, &left, 1);
	struct framing before = f;
	framing_saw(&f, now + 3 * LOOK, &left, 1);
	double second_goal = f.goal.x, turn = now + 3 * LOOK;
	CHECK(second_goal < first_goal && second_goal > start);
	double last = start;
	for (double t = first_move; t < done_at(&f) + LOOK; t += TICK) {
		double x = framing_view(t < turn ? &before : &f, t).x;
		CHECK(x <= first_goal + SETTLED);
		if (t < turn)
			CHECK(x >= last - SETTLED);
		else
			CHECK(x >= second_goal - SETTLED);
		last = x;
	}
	CHECK(fabs(last - second_goal) < 1e-3);
	double ahead = (framing_view(&before, turn).x - framing_view(&before, turn - TICK).x) / TICK;
	double after = (framing_view(&f, turn + TICK).x - framing_view(&f, turn).x) / TICK;
	CHECK(ahead > 0.05);
	CHECK(fabs(after - ahead) < SPEED_JUMP_MOST);
}

static void a_new_goal_ahead_is_never_passed(void)
{
	for (double share = 1; share <= 3; share += 0.5) {
		struct glide g = { .from = 0, .to = 1, .start = 0, .seconds = 1 };
		double velocity, at = framing_glide_at(&g, 0.5, &velocity);
		double goal = 0.8, seconds = share * (goal - at) / velocity;
		framing_glide_to(&g, 0.5, at, velocity, goal, seconds);
		CHECK(fabs(g.velocity - velocity) < SETTLED);
		double last = at;
		for (double t = 0.5; t < 0.5 + seconds + 2 * TICK; t += TICK) {
			double x = framing_glide_at(&g, t, NULL);
			CHECK(x <= goal + SETTLED);
			CHECK(x >= last - SETTLED);
			last = x;
		}
		CHECK(fabs(last - goal) < SETTLED);
	}
}

static void zoom_only_grows_while_zooming_in_even_when_retargeted(void)
{
	struct framing f = framed_on(2.0);
	struct face far = face_at(0.5, 0.4, 0.15), nearer = face_at(0.5, 0.4, 0.21);
	double now = look_for(&f, 0, 2.0, &far, 1);
	double first_move = now - LOOK;
	CHECK(f.goal.zoom > 1.9);
	framing_saw(&f, now, &nearer, 1);
	struct framing before = f;
	framing_saw(&f, now + LOOK, &nearer, 1);
	double retarget = now + LOOK, zoomed = f.goal.zoom;
	CHECK(zoomed > FRAMING_LEAST_ZOOM && zoomed < 1.9);
	CHECK(framing_view(&before, retarget).zoom < zoomed);
	double last = 1;
	for (double t = first_move; t < done_at(&f) + LOOK; t += TICK) {
		double zoom = framing_view(t < retarget ? &before : &f, t).zoom;
		CHECK(zoom >= last - SETTLED);
		if (t >= retarget)
			CHECK(zoom <= zoomed + SETTLED);
		last = zoom;
	}
	CHECK(fabs(last - zoomed) < 1e-3);
}

static void a_zoom_near_the_threshold_moves_once(void)
{
	struct framing f = framed_on(2.0);
	struct face in = face_at(0.5, 0.45, 1 / (3 * 1.35)), around = face_at(0.5, 0.45, 1 / (3 * 1.25));
	int moves = 0;
	double now = 0;
	for (int i = 0; i < 24; i++, now += LOOK) {
		struct view was = f.goal;
		framing_saw(&f, now, (i / 2) % 2 ? &in : &around, 1);
		moves += memcmp(&was, &f.goal, sizeof(was)) != 0;
	}
	CHECK(moves == 1);
	CHECK(f.goal.zoom > 1);
}

static void the_crop_stays_inside_with_even_sizes(void)
{
	const double zooms[] = { FRAMING_LEAST_ZOOM, 2.0 }, places[] = { 0, 0.5, 1 };
	const int sizes[][2] = { { 1920, 1080 }, { 2560, 1440 }, { 1280, 722 } };
	for (size_t z = 0; z < sizeof(zooms) / sizeof(zooms[0]); z++)
		for (size_t k = 0; k < sizeof(sizes) / sizeof(sizes[0]); k++)
			for (size_t p = 0; p < sizeof(places) / sizeof(places[0]); p++) {
				int width = sizes[k][0], height = sizes[k][1];
				struct view view = { .x = places[p], .y = places[2 - p], .zoom = zooms[z] };
				struct crop crop = framing_crop(view, width, height);
				CHECK(crop.left % 2 == 0 && crop.top % 2 == 0 && crop.width % 2 == 0 && crop.height % 2 == 0);
				CHECK(crop.left >= 0 && crop.top >= 0);
				CHECK(crop.left + crop.width <= width && crop.top + crop.height <= height);
				CHECK(fabs(crop.width - width / view.zoom) <= 2 && fabs(crop.height - height / view.zoom) <= 2);
				if (view.x == 0)
					CHECK(crop.left == 0);
				if (view.x == 1)
					CHECK(crop.left + crop.width == width);
			}
	struct crop whole = framing_crop((struct view){ .x = 0.5, .y = 0.5, .zoom = 1 }, 1920, 1080);
	CHECK(whole.left == 0 && whole.top == 0 && whole.width == 1920 && whole.height == 1080);
}

static void a_near_face_off_centre_is_brought_towards_the_middle(void)
{
	struct framing f = framed_on(FRAMING_LEAST_ZOOM);
	struct face aside = face_at(0.33, 0.66, 0.34);
	double now = settle_on(&f, aside);
	struct view view = framing_view(&f, now);
	double half = 0.5 / view.zoom;
	CHECK(fabs(view.zoom - FRAMING_LEAST_ZOOM) < SETTLED);
	CHECK(fabs((0.33 - view.x) / (2 * half)) < 0.1);
	CHECK(aside.y >= view.y - half && aside.y + aside.height <= view.y + half);

	struct face high = face_at(0.36, 0.36, 0.38);
	now = look_for(&f, now, now + 3.0, &high, 1);
	half = 0.5 / f.goal.zoom;
	CHECK(f.goal.zoom > 1);
	CHECK(high.y - fmax(f.goal.y - half, 0) >= fmin(high.y, 0.3 * high.height) - SETTLED);

	struct face across = face_at(0.6, 0.6, 0.34);
	now = look_for(&f, now, now + 3.0, &across, 1);
	CHECK(fabs(f.goal.x - 0.6) < 0.1);
	CHECK(fabs(f.goal.zoom - FRAMING_LEAST_ZOOM) < SETTLED);

	struct face close = face_at(0.5, 0.5, 0.6);
	look_for(&f, now, now + 3.0, &close, 1);
	CHECK(f.goal.zoom == 1);
}

static void a_near_face_already_in_the_middle_moves_nothing(void)
{
	struct framing f = framed_on(FRAMING_LEAST_ZOOM);
	struct face face = face_at(0.46, 0.55, 0.34);
	look_for(&f, 0, 4.0, &face, 1);
	CHECK(f.goal.zoom == 1);
	CHECK(!f.proposed);
}

static void zoom_takes_longer_than_pan(void)
{
	struct framing f = framed_on(2.0);
	struct face face = face_at(0.6, 0.45, 0.15);
	look_for(&f, 0, 2.0, &face, 1);
	CHECK(f.goal.zoom > 1);
	CHECK(f.zoom.seconds > f.x.seconds);
	CHECK(f.x.seconds >= 1.0 && f.x.seconds <= 1.5);
}

static void a_lost_face_is_held_then_drifts_slowly_back(void)
{
	struct framing f = framed_on(2.0);
	struct face face = face_at(0.6, 0.4, 0.2);
	double now = settle_on(&f, face);
	double last_seen = now - LOOK;
	struct view framed = framing_view(&f, now);
	CHECK(framed.zoom > 1);
	for (; now < last_seen + 3.0 - SETTLED; now += LOOK) {
		framing_saw(&f, now, NULL, 0);
		struct view held = framing_view(&f, now);
		CHECK(fabs(held.zoom - framed.zoom) < SETTLED && fabs(held.x - framed.x) < SETTLED);
		CHECK(framing_next_look(&f, now) < LOOK);
	}
	framing_saw(&f, now, NULL, 0);
	CHECK(f.goal.zoom == 1);
	double drift_start = now;
	CHECK(framing_view(&f, drift_start + 1.5).zoom > 1.05);
	CHECK(done_at(&f) - drift_start > 3.0);
	CHECK(fabs(framing_view(&f, done_at(&f)).zoom - 1) < SETTLED);
}

static void a_group_is_framed_whole_and_small_faces_are_left_out(void)
{
	struct framing f = framed_on(2.0);
	struct face two[] = { face_at(0.35, 0.4, 0.15), face_at(0.65, 0.4, 0.15) };
	double now = look_for(&f, 0, 2.0, two, 2);
	now = look_for(&f, now, done_at(&f) + LOOK, two, 2);
	struct view both = f.goal;
	double half = 0.5 / both.zoom;
	CHECK(fabs(both.x - 0.5) < 0.02);
	CHECK(both.x - half <= two[0].x && both.x + half >= two[1].x + two[1].width);

	struct face three[] = { two[0], two[1], face_at(0.92, 0.2, 0.04) };
	now = look_for(&f, now, now + 3.0, three, 3);
	CHECK(memcmp(&f.goal, &both, sizeof(both)) == 0);
}

static void a_new_face_waits_a_second_and_a_leaving_one_is_held(void)
{
	struct framing f = framed_on(2.0);
	struct face alone = face_at(0.4, 0.4, 0.15);
	double now = settle_on(&f, alone);
	struct view one = f.goal;
	struct face two[] = { alone, face_at(0.75, 0.4, 0.15) };
	framing_saw(&f, now, two, 2);
	framing_saw(&f, now + LOOK, two, 2);
	CHECK(memcmp(&f.goal, &one, sizeof(one)) == 0);
	now = look_for(&f, now + 2 * LOOK, now + 2.5, two, 2);
	now = look_for(&f, now, done_at(&f) + LOOK, two, 2);
	struct view both = f.goal;
	CHECK(both.x > one.x);
	double left_at = now;
	now = look_for(&f, now, left_at + 2.0, &alone, 1);
	CHECK(memcmp(&f.goal, &both, sizeof(both)) == 0);
	now = look_for(&f, now, left_at + 4.0, &alone, 1);
	CHECK(f.goal.x < both.x);
}

static void switching_off_goes_back_to_the_whole_picture(void)
{
	struct framing f = framed_on(2.0);
	double now = settle_on(&f, face_at(0.6, 0.4, 0.2));
	CHECK(f.goal.zoom > 1);
	framing_switch(&f, now, false);
	CHECK(f.goal.zoom == 1);
	CHECK(fabs(framing_view(&f, done_at(&f)).zoom - 1) < SETTLED);
	struct face face = face_at(0.6, 0.4, 0.2);
	look_for(&f, now, now + 3.0, &face, 1);
	CHECK(f.goal.zoom == 1);
}

static void zoom_stays_within_the_room_and_takes_a_real_step(void)
{
	CHECK(fabs(framing_zoom_most(framing_room(1920, 1080, 1920, 1080)) - FRAMING_LEAST_ZOOM) < SETTLED);
	CHECK(fabs(framing_room(3840, 2160, 1920, 1080) - 2) < SETTLED);
	CHECK(fabs(framing_room(7680, 4320, 1920, 1080) - FRAMING_ROOM_MOST) < SETTLED);
	CHECK(fabs(framing_room(2592, 1944, 1920, 1080) - 1.35) < SETTLED);

	struct framing far = framed_on(1.5);
	struct face small = face_at(0.5, 0.4, 0.05);
	look_for(&far, 0, 2.0, &small, 1);
	CHECK(fabs(far.goal.zoom - 1.5) < SETTLED);

	struct framing near = framed_on(2.0);
	struct face big = face_at(0.5, 0.45, 0.28);
	look_for(&near, 0, 2.0, &big, 1);
	CHECK(near.goal.zoom == 1);
	for (double t = 0; t < 3; t += TICK) {
		struct view view = framing_view(&far, t);
		CHECK(view.zoom >= 1 && view.zoom <= 1.5 + SETTLED);
		CHECK(view.x - 0.5 / view.zoom >= -SETTLED && view.x + 0.5 / view.zoom <= 1 + SETTLED);
	}
}

static void put_varint(unsigned char *bytes, size_t *at, uint64_t value)
{
	do {
		unsigned char byte = value & 0x7f;
		value >>= 7;
		bytes[(*at)++] = (unsigned char)(byte | (value ? 0x80 : 0));
	} while (value);
}

static void put_bytes(unsigned char *bytes, size_t *at, unsigned number, const unsigned char *inner, size_t length)
{
	put_varint(bytes, at, (uint64_t)number << 3 | 2);
	put_varint(bytes, at, length);
	memcpy(bytes + *at, inner, length);
	*at += length;
}

static size_t made_model(unsigned char *model, const char *input)
{
	unsigned char shape[64], tensor[96], type[128], value[192], graph[256];
	size_t shape_length = 0, tensor_length = 0, type_length = 0, value_length = 0, graph_length = 0, model_length = 0;
	const int sides[] = { 1, 3, 640, 640 };
	for (int i = 0; i < 4; i++) {
		unsigned char dim[8];
		size_t dim_length = 0;
		put_varint(dim, &dim_length, 1 << 3);
		put_varint(dim, &dim_length, (uint64_t)sides[i]);
		put_bytes(shape, &shape_length, 1, dim, dim_length);
	}
	put_varint(tensor, &tensor_length, 1 << 3);
	put_varint(tensor, &tensor_length, 1);
	put_bytes(tensor, &tensor_length, 2, shape, shape_length);
	put_bytes(type, &type_length, 1, tensor, tensor_length);
	put_bytes(value, &value_length, 1, (const unsigned char *)input, strlen(input));
	put_bytes(value, &value_length, 2, type, type_length);
	put_bytes(graph, &graph_length, 1, (const unsigned char *)"node", 4);
	put_bytes(graph, &graph_length, 11, value, value_length);
	put_varint(model, &model_length, 1 << 3);
	put_varint(model, &model_length, 7);
	put_bytes(model, &model_length, 7, graph, graph_length);
	return model_length;
}

static void the_model_input_takes_the_thumbnail_size(void)
{
	unsigned char model[512], before[512];
	size_t length = made_model(model, "input");
	memcpy(before, model, length);
	CHECK(faces_reshape_model(model, length, 192, 320));
	unsigned char was[] = { 0x08, 0x80, 0x05, 0x0a, 0x03, 0x08, 0x80, 0x05 };
	unsigned char now[] = { 0x08, 0xc0, 0x01, 0x0a, 0x03, 0x08, 0xc0, 0x02 };
	CHECK(memmem(before, length, was, sizeof(was)) != NULL);
	CHECK(memmem(model, length, now, sizeof(now)) != NULL);
	CHECK(memmem(model, length, was, sizeof(was)) == NULL);

	unsigned char other[512];
	size_t other_length = made_model(other, "pixels");
	CHECK(!faces_reshape_model(other, other_length, 192, 320));
	CHECK(!faces_reshape_model(model, length, 192, 320));
	CHECK(!faces_reshape_model(before, length / 2, 192, 320));
	CHECK(faces_input_side(180) == 192 && faces_input_side(320) == 320);
}

static void a_strong_cell_becomes_a_face_and_its_echo_goes(void)
{
	enum { WIDTH = 320, HEIGHT = 192 };
	static float score[FACES_LEVELS][(WIDTH / 8) * (HEIGHT / 8)], object[FACES_LEVELS][(WIDTH / 8) * (HEIGHT / 8)];
	static float box[FACES_LEVELS][(WIDTH / 8) * (HEIGHT / 8) * 4];
	struct face_maps maps;
	for (int level = 0; level < FACES_LEVELS; level++) {
		maps.score[level] = score[level];
		maps.object[level] = object[level];
		maps.box[level] = box[level];
	}
	int columns = WIDTH / 8, cell = 10 * columns + 20;
	score[0][cell] = object[0][cell] = 0.95f;
	box[0][cell * 4 + 0] = 0.5f;
	box[0][cell * 4 + 1] = 0.5f;
	box[0][cell * 4 + 2] = logf(4);
	box[0][cell * 4 + 3] = logf(5);
	score[0][cell + 1] = object[0][cell + 1] = 0.8f;
	box[0][(cell + 1) * 4 + 0] = -0.5f;
	box[0][(cell + 1) * 4 + 1] = 0.5f;
	box[0][(cell + 1) * 4 + 2] = logf(4);
	box[0][(cell + 1) * 4 + 3] = logf(5);
	int column16 = WIDTH / 16, weak = 2 * column16 + 2;
	score[1][weak] = object[1][weak] = 0.5f;
	struct face found[FACES_MOST];
	int count = faces_decode(&maps, WIDTH, HEIGHT, WIDTH, 180, found, FACES_MOST);
	CHECK(count == 1);
	CHECK(fabs(found[0].x - (20.5 * 8 - 16) / WIDTH) < 1e-4);
	CHECK(fabs(found[0].y - (10.5 * 8 - 20) / 180.0) < 1e-4);
	CHECK(fabs(found[0].width - 32.0 / WIDTH) < 1e-4);
	CHECK(fabs(found[0].height - 40.0 / 180) < 1e-4);
	CHECK(fabs(found[0].score - 0.95) < 1e-4);
}

int main(void)
{
	a_face_counts_after_a_second_and_two_agreeing_looks();
	small_moves_inside_the_comfort_zone_move_nothing();
	leaving_the_comfort_zone_moves_after_two_agreeing_looks();
	a_look_the_next_one_doesnt_confirm_moves_nothing();
	a_move_never_overshoots_even_when_turned_around();
	a_new_goal_ahead_is_never_passed();
	zoom_only_grows_while_zooming_in_even_when_retargeted();
	a_zoom_near_the_threshold_moves_once();
	the_crop_stays_inside_with_even_sizes();
	a_near_face_off_centre_is_brought_towards_the_middle();
	a_near_face_already_in_the_middle_moves_nothing();
	zoom_takes_longer_than_pan();
	a_lost_face_is_held_then_drifts_slowly_back();
	a_group_is_framed_whole_and_small_faces_are_left_out();
	a_new_face_waits_a_second_and_a_leaving_one_is_held();
	switching_off_goes_back_to_the_whole_picture();
	zoom_stays_within_the_room_and_takes_a_real_step();
	the_model_input_takes_the_thumbnail_size();
	a_strong_cell_becomes_a_face_and_its_echo_goes();
	if (failures) {
		fprintf(stderr, "framing-test: %d checks failed\n", failures);
		return 1;
	}
	printf("framing-test: all checks passed\n");
	return 0;
}
