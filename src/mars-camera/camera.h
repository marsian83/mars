#ifndef MARS_CAMERA_H
#define MARS_CAMERA_H

#include <stdbool.h>
#include <stdio.h>
#include <string.h>

#define CAMERA_WIDTH 1920
#define CAMERA_HEIGHT 1080
#define CAMERA_FRAME_SIZE (CAMERA_WIDTH * CAMERA_HEIGHT * 2)

#define CAMERA_FRAMES_FD 3
#define CAMERA_READY_FD 4
#define CAMERA_GATE_FD 5
#define CAMERA_HELD_FD 6
#define CAMERA_FEED_FD 7

#define CAMERA_GATE_OPEN 'o'
#define CAMERA_GATE_CLOSE 'c'
#define CAMERA_GATE_SHARE 's'
#define CAMERA_GATE_HANG_UP 'h'
#define CAMERA_SAID_READY "ready"
#define CAMERA_SAID_HELD "held"
#define CAMERA_SAID_SHUT "shut"
#define CAMERA_SAID_PREVIEW "preview"
#define CAMERA_SAID_FRAMING "framing"
#define CAMERA_FRAMING_READY "ready"
#define CAMERA_FRAMING_UNAVAILABLE "unavailable"
#define CAMERA_KEYFRAME_BIT 0x01
#define CAMERA_AU_HEADER_SIZE 11
#define CAMERA_EXIT_RESTART_NOW 75

#define CAMERA_INTEL_DIR "/usr/lib/mars-camera/intel"
#define CAMERA_PSYS "/dev/ipu7-psys0"
#define CAMERA_FACE_MODEL "/usr/lib/mars-camera/face-finder.onnx"

#define PREVIEW_WIDTH 960
#define PREVIEW_HEIGHT 540

enum kind { BUILTIN, USB, LINK, KIND_COUNT };

static const char *const kind_names[KIND_COUNT] = { [BUILTIN] = "builtin", [USB] = "usb", [LINK] = "link" };

static inline const char *kind_name(enum kind kind)
{
	return (unsigned)kind < KIND_COUNT ? kind_names[kind] : "link";
}

static inline bool kind_from_name(const char *name, enum kind *kind)
{
	for (int k = 0; k < KIND_COUNT; k++) {
		if (strcmp(kind_names[k], name) == 0) {
			*kind = (enum kind)k;
			return true;
		}
	}
	return false;
}

enum setting_index {
	SETTING_EFFECTS,
	SETTING_FPS,
	SETTING_MIRROR,
	SETTING_FRAMING,
	SETTING_EXPOSURE,
	SETTING_SHADOWS,
	SETTING_WARMTH,
	SETTING_SATURATION,
	SETTING_CONTRAST,
	SETTING_BRIGHTNESS,
	SETTING_SKIN,
	SETTING_DENOISE,
	SETTING_SHARPNESS,
	SETTING_COUNT,
	SETTING_FIRST_PICTURE = SETTING_EXPOSURE,
};

struct setting {
	const char *name;
	double lowest;
	double highest;
	double neutral;
	bool whole;
};

static const struct setting settings[SETTING_COUNT] = {
	[SETTING_EFFECTS] = { "effects", 0, 1, 1, true },
	[SETTING_FPS] = { "fps", 5, 30, 30, true },
	[SETTING_MIRROR] = { "mirror", 0, 1, 0, true },
	[SETTING_FRAMING] = { "framing", 0, 1, 1, true },
	[SETTING_EXPOSURE] = { "exposure", -3, 3, 0, false },
	[SETTING_SHADOWS] = { "shadows", -100, 100, 0, false },
	[SETTING_WARMTH] = { "warmth", -100, 100, 0, false },
	[SETTING_SATURATION] = { "saturation", 0, 200, 100, false },
	[SETTING_CONTRAST] = { "contrast", 50, 150, 100, false },
	[SETTING_BRIGHTNESS] = { "brightness", -50, 50, 0, false },
	[SETTING_SKIN] = { "skin", 0, 100, 0, false },
	[SETTING_DENOISE] = { "denoise", 0, 100, 0, false },
	[SETTING_SHARPNESS] = { "sharpness", -100, 100, 0, false },
};

static inline int setting_index(const char *name)
{
	for (int k = 0; k < SETTING_COUNT; k++)
		if (strcmp(settings[k].name, name) == 0)
			return k;
	return -1;
}

static inline double setting_default(int k, enum kind kind)
{
	switch (k) {
	case SETTING_EFFECTS:
		return kind != USB;
	case SETTING_FRAMING:
		return kind == BUILTIN;
	default:
		return settings[k].neutral;
	}
}

static inline void read_settings(const char *path, enum kind kind, double *values, bool *have)
{
	for (int k = 0; k < SETTING_COUNT; k++) {
		values[k] = setting_default(k, kind);
		have[k] = false;
	}
	FILE *file = fopen(path, "re");
	if (!file)
		return;
	char line[256];
	while (fgets(line, sizeof(line), file)) {
		char name[64];
		double value;
		if (sscanf(line, " %63[a-z_] = %lf", name, &value) != 2)
			continue;
		int k = setting_index(name);
		if (k >= 0) {
			values[k] = value;
			have[k] = true;
		}
	}
	fclose(file);
}

#endif
