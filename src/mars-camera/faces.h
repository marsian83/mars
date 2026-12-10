#ifndef MARS_CAMERA_FACES_H
#define MARS_CAMERA_FACES_H

#include <stdbool.h>
#include <stddef.h>

#include "framing.h"
#include "picture.h"

#define FACES_MOST 8
#define FACES_LEVELS 3
#define FACES_ALIGN 32

struct faces;

struct face_maps {
	const float *score[FACES_LEVELS];
	const float *object[FACES_LEVELS];
	const float *box[FACES_LEVELS];
};

struct faces *faces_open(const char *model_path, int width, int height, char *why, size_t why_size);
int faces_find(struct faces *f, const struct nv12 *picture, struct face *found, int most, char *why, size_t why_size);
void faces_close(struct faces *f);

int faces_input_side(int side);
bool faces_reshape_model(unsigned char *model, size_t size, int input_height, int input_width);
int faces_decode(const struct face_maps *maps, int input_width, int input_height, int width, int height,
		 struct face *found, int most);

#endif
