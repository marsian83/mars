#ifndef MARS_CAMERA_PICTURE_H
#define MARS_CAMERA_PICTURE_H

#include <stdint.h>

struct nv12 {
	uint8_t *y;
	uint8_t *uv;
	int width;
	int height;
	int stride_y;
	int stride_uv;
};

#endif
