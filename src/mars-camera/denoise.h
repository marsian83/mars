#ifndef MARS_CAMERA_DENOISE_H
#define MARS_CAMERA_DENOISE_H

#include "picture.h"

struct denoiser;

struct denoiser *denoiser_new(int width, int height);
void denoiser_free(struct denoiser *d);
void denoiser_forget(struct denoiser *d);
void denoiser_run(struct denoiser *d, struct nv12 *frame, double strength);
double denoiser_noise(const struct denoiser *d);

#endif
