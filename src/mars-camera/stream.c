#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <glob.h>
#include <linux/videodev2.h>
#include <signal.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/xattr.h>
#include <unistd.h>

#include <gio/gio.h>
#include <glib-unix.h>
#include <gst/gst.h>
#include <gst/video/video.h>

#include "camera.h"
#include "denoise.h"
#include "elements.h"
#include "framer.h"
#include "framing.h"

#define FPS_DEFAULT 30
#define KELVIN_AT_NO_WARMTH 4000
#define KELVIN_PER_WARMTH 15
#define KELVIN_SPREAD 200
#define METERED_HALF_SIZE 200
#define WDR_NEUTRAL 100
#define SKIN_TONE_OFF 3
#define SKIN_TONE_SPAN 6
#define SHARPEN_OFF 44
#define SHARPEN_MOST 64
#define HAL_BUFFERS 10
#define STALL_TICK_MS 25
#define HOLD_AFTER_US 50000
#define FEED_READ_SIZE (256 << 10)
#define FEED_INBOX_KEEP (1 << 20)
#define MOST_UNIT (16 << 20)
#define SMOOTH_FPS 23.9
#define PREVIEW_PERMS 0660
#define PREVIEW_HELD_MOST 16
#define PREVIEW_KNOCKS 16
#define RELAY_CHUNK 4096
#define SHM_AREA_PREFIX "/dev/shm/shmpipe."
#define ACPI_PREFIX "acpi:"
#define CPU_BRIGHTNESS_SCALE 255.0
#define VA_TRIAL_TIMEOUT (3 * GST_SECOND)
#define VA_TRIAL                                                                                                         \
	"videotestsrc num-buffers=2 ! video/x-raw,format=NV12,width=64,height=64,framerate=30/1 ! "                      \
	"vapostproc video-direction=horiz ! video/x-raw(memory:VAMemory),format=NV12,width=32,height=32 ! "              \
	"vacompositor start-time-selection=first ! "                                                                     \
	"video/x-raw,format=NV12,width=32,height=32,framerate=30/1 ! fakesink name=arrived sync=false"
#define VA_YUY2_TRIAL                                                                                                    \
	"videotestsrc num-buffers=2 ! video/x-raw,format=NV12,width=64,height=64,framerate=30/1 ! "                      \
	"vapostproc ! video/x-raw(memory:VAMemory),format=NV12,width=32,height=32 ! "                                    \
	"vapostproc ! video/x-raw,format=YUY2,width=32,height=32 ! fakesink name=arrived sync=false"

struct stream;

static void finish(struct stream *s, int exit_code);

typedef void (*branch_broke)(struct stream *s, const char *why);

struct fence {
	struct stream *stream;
	branch_broke broke;
	GPtrArray *parts;
	gint broken;
};

struct choices {
	double value[SETTING_COUNT];
	int fps;
	bool mirror;
	bool effects;
	bool framing;
};

struct options {
	const char *camera;
	const char *conf;
	const char *device;
	const char *preview;
	enum kind kind;
	bool kind_known;
};

struct mode {
	guint32 format;
	int width;
	int height;
	guint32 interval_num;
	guint32 interval_den;
	double fps;
};

struct pick {
	struct mode best;
	bool found;
	int width;
	int height;
	int most_width;
	int most_height;
	bool effects;
	bool roomy;
	bool large_jpeg;
};

struct plan {
	const char *source;
	bool effects;
	bool gpu;
	bool gpu_finishes;
	bool framed;
	const char *turn_options;
	const char *turn;
	int width;
	int height;
	int work_width;
	int work_height;
	const char *rate;
	const char *preview_socket;
};

struct stream {
	GMainLoop *loop;
	GstElement *pipeline;
	GstElement *hal;
	GstElement *post;
	GstElement *balance;
	GstElement *fitted;
	GstElement *turn;
	GstElement *feed;
	enum kind kind;
	int rotation;
	int width;
	int height;
	gsize frame_size;
	GstElement *plain_gate;
	GstElement *look_gate;
	struct fence preview;
	struct framer *framer;
	struct fence sight;
	bool gpu;
	bool gpu_finishes;
	bool can_frame;
	struct denoiser *denoiser;
	GstVideoInfo frame_info;
	bool frame_info_known;
	gint denoise_percent;
	const char *config_path;
	const char *preview_path;
	char *preview_sink;
	GFile *config_file;
	const char *source_name;
	struct choices choices;
	int preview_clients;
	GPtrArray *viewers;
	int exit_code;
	GMutex gate_lock;
	bool gate_open;
	GstBuffer *shown;
	gint64 last_write;
	GstBuffer *waiting;
	GstVideoInfo out_info;
	bool out_known;
	guint8 *packed;
	guint8 *inbox;
	gsize inbox_length;
	gsize inbox_size;
};

static void set_number(GstElement *element, const char *property, double value)
{
	if (!element)
		return;
	GParamSpec *spec = g_object_class_find_property(G_OBJECT_GET_CLASS(element), property);
	if (G_IS_PARAM_SPEC_INT(spec)) {
		GParamSpecInt *range = G_PARAM_SPEC_INT(spec);
		int rounded = (int)(value < 0 ? value - 0.5 : value + 0.5);
		g_object_set(element, property, CLAMP(rounded, range->minimum, range->maximum), NULL);
	} else if (G_IS_PARAM_SPEC_FLOAT(spec)) {
		GParamSpecFloat *range = G_PARAM_SPEC_FLOAT(spec);
		g_object_set(element, property, (float)CLAMP(value, range->minimum, range->maximum), NULL);
	} else if (G_IS_PARAM_SPEC_DOUBLE(spec)) {
		GParamSpecDouble *range = G_PARAM_SPEC_DOUBLE(spec);
		g_object_set(element, property, CLAMP(value, range->minimum, range->maximum), NULL);
	}
}

static void apply_warmth(GstElement *hal, double warmth)
{
	if (!hal)
		return;
	if (warmth == 0) {
		gst_util_set_object_arg(G_OBJECT(hal), "awb-mode", "auto");
		return;
	}
	int kelvin = KELVIN_AT_NO_WARMTH + (int)(KELVIN_PER_WARMTH * warmth);
	char range[32];
	snprintf(range, sizeof(range), "%d~%d", kelvin - KELVIN_SPREAD, kelvin + KELVIN_SPREAD);
	g_object_set(hal, "cct-range", range, NULL);
	gst_util_set_object_arg(G_OBJECT(hal), "awb-mode", "cct_range");
}

static double sharpen_for(double sharpness)
{
	double room = sharpness < 0 ? SHARPEN_OFF : SHARPEN_MOST - SHARPEN_OFF;
	return SHARPEN_OFF + room * sharpness / 100;
}

static const char *direction(int rotation, bool mirror)
{
	switch (rotation) {
	case 90:
		return mirror ? "ul-lr" : "90r";
	case 180:
		return mirror ? "vert" : "180";
	case 270:
		return mirror ? "ur-ll" : "90l";
	default:
		return mirror ? "horiz" : "identity";
	}
}

static const char *turn_direction(const struct stream *s)
{
	return direction(s->rotation, s->choices.effects && s->choices.mirror);
}

static char *upright_caps(int rotation, int width, int height)
{
	bool quarter = rotation == 90 || rotation == 270;
	return g_strdup_printf("video/x-raw(memory:VAMemory),format=NV12,width=%d,height=%d,pixel-aspect-ratio=1/1",
			       quarter ? height : width, quarter ? width : height);
}

static void turn_to(struct stream *s, int rotation)
{
	s->rotation = rotation;
	if (s->fitted) {
		char *caps = upright_caps(rotation, s->width, s->height);
		gst_util_set_object_arg(G_OBJECT(s->fitted), "caps", caps);
		g_free(caps);
	}
	gst_util_set_object_arg(G_OBJECT(s->turn), "video-direction", turn_direction(s));
}

static struct choices in_effect(const struct choices *chosen)
{
	struct choices choices = *chosen;
	if (choices.effects)
		return choices;
	for (int k = SETTING_FIRST_PICTURE; k < SETTING_COUNT; k++)
		choices.value[k] = settings[k].neutral;
	choices.mirror = false;
	choices.framing = false;
	return choices;
}

static void apply_choices(struct stream *s)
{
	struct choices choices = in_effect(&s->choices);
	const double *v = choices.value;
	GstElement *look = s->balance ? s->balance : s->post;
	if (s->turn)
		gst_util_set_object_arg(G_OBJECT(s->turn), "video-direction", turn_direction(s));
	set_number(s->hal, "ev", v[SETTING_EXPOSURE]);
	set_number(s->hal, "wdr-level", WDR_NEUTRAL + v[SETTING_SHADOWS]);
	apply_warmth(s->hal, v[SETTING_WARMTH]);
	set_number(look, "saturation", v[SETTING_SATURATION] / 100);
	set_number(look, "contrast", v[SETTING_CONTRAST] / 100);
	set_number(look, "brightness", s->balance ? v[SETTING_BRIGHTNESS] / CPU_BRIGHTNESS_SCALE : v[SETTING_BRIGHTNESS]);
	set_number(s->post, "skin-tone", SKIN_TONE_OFF + SKIN_TONE_SPAN * v[SETTING_SKIN] / 100);
	g_atomic_int_set(&s->denoise_percent, (gint)v[SETTING_DENOISE]);
	set_number(s->post, "sharpen", sharpen_for(v[SETTING_SHARPNESS]));
	if (s->framer)
		framer_switch(s->framer, choices.framing);
}

static struct choices read_choices(const char *path, enum kind kind)
{
	struct choices choices;
	bool have[SETTING_COUNT];
	read_settings(path, kind, choices.value, have);
	const struct setting *fps = &settings[SETTING_FPS];
	choices.fps = (int)CLAMP(choices.value[SETTING_FPS], fps->lowest, fps->highest);
	choices.mirror = choices.value[SETTING_MIRROR] != 0;
	choices.effects = choices.value[SETTING_EFFECTS] != 0;
	choices.framing = choices.value[SETTING_FRAMING] != 0;
	return choices;
}

static void on_config_changed(GFileMonitor *monitor, GFile *file, GFile *other, GFileMonitorEvent event, gpointer data)
{
	(void)monitor;
	struct stream *s = data;
	if (event != G_FILE_MONITOR_EVENT_CHANGES_DONE_HINT && event != G_FILE_MONITOR_EVENT_CREATED &&
	    event != G_FILE_MONITOR_EVENT_MOVED_IN && event != G_FILE_MONITOR_EVENT_RENAMED &&
	    event != G_FILE_MONITOR_EVENT_DELETED && event != G_FILE_MONITOR_EVENT_MOVED_OUT)
		return;
	GFile *changed = event == G_FILE_MONITOR_EVENT_RENAMED ? other : file;
	if (!changed || !g_file_equal(changed, s->config_file))
		return;
	struct choices choices = read_choices(s->config_path, s->kind);
	bool new_rate = s->kind == BUILTIN && choices.fps != s->choices.fps;
	bool new_pipeline = s->kind == USB && (choices.effects != s->choices.effects ||
					       (choices.effects && s->can_frame && choices.framing != s->choices.framing));
	if (new_rate || new_pipeline) {
		finish(s, CAMERA_EXIT_RESTART_NOW);
		return;
	}
	s->choices = choices;
	apply_choices(s);
}

static int sensor_rotation(void)
{
	glob_t found;
	int rotation = 0;
	if (glob("/dev/v4l-subdev*", 0, NULL, &found) != 0)
		return 0;
	for (size_t i = 0; i < found.gl_pathc; i++) {
		int fd = open(found.gl_pathv[i], O_RDWR | O_CLOEXEC);
		if (fd < 0)
			continue;
		struct v4l2_control control = { .id = V4L2_CID_CAMERA_SENSOR_ROTATION };
		if (ioctl(fd, VIDIOC_G_CTRL, &control) == 0) {
			rotation = control.value;
			struct v4l2_control hflip = { .id = V4L2_CID_HFLIP, .value = 0 };
			struct v4l2_control vflip = { .id = V4L2_CID_VFLIP, .value = 0 };
			ioctl(fd, VIDIOC_S_CTRL, &hflip);
			ioctl(fd, VIDIOC_S_CTRL, &vflip);
			close(fd);
			break;
		}
		close(fd);
	}
	globfree(&found);
	return rotation;
}

static bool element_exists(const char *name)
{
	GstElementFactory *factory = gst_element_factory_find(name);
	if (!factory)
		return false;
	gst_object_unref(factory);
	return true;
}

static bool picture_arrived(GstElement *trial)
{
	GstElement *sink = named(trial, "arrived");
	GstSample *last = NULL;
	g_object_get(sink, "last-sample", &last, NULL);
	gst_object_unref(sink);
	if (!last)
		return false;
	gst_sample_unref(last);
	return true;
}

static bool trial_works(const char *description)
{
	GError *error = NULL;
	GstElement *trial = gst_parse_launch(description, &error);
	if (error) {
		g_error_free(error);
		if (trial)
			gst_object_unref(trial);
		return false;
	}
	bool works = false;
	if (gst_element_set_state(trial, GST_STATE_PLAYING) != GST_STATE_CHANGE_FAILURE) {
		GstBus *bus = gst_element_get_bus(trial);
		GstMessage *end = gst_bus_timed_pop_filtered(bus, VA_TRIAL_TIMEOUT, GST_MESSAGE_EOS | GST_MESSAGE_ERROR);
		works = end && GST_MESSAGE_TYPE(end) == GST_MESSAGE_EOS && picture_arrived(trial);
		if (end)
			gst_message_unref(end);
		gst_object_unref(bus);
	}
	gst_element_set_state(trial, GST_STATE_NULL);
	gst_object_unref(trial);
	return works;
}

static bool va_works(void)
{
	return element_exists("vapostproc") && element_exists("vacompositor") && trial_works(VA_TRIAL);
}

static bool va_adjusts_colour(void)
{
	GstElement *post = gst_element_factory_make("vapostproc", NULL);
	if (!post)
		return false;
	bool adjusts = g_object_class_find_property(G_OBJECT_GET_CLASS(post), "saturation") != NULL;
	gst_object_unref(post);
	return adjusts;
}

static bool va_finishes(void)
{
	return va_adjusts_colour() && trial_works(VA_YUY2_TRIAL);
}

static bool hal_available(void)
{
	int fd = open(CAMERA_PSYS, O_RDWR | O_CLOEXEC);
	if (fd < 0)
		return false;
	close(fd);
	return element_exists("icamerasrc");
}

static char *firmware_path(const char *camera)
{
	if (!g_str_has_prefix(camera, ACPI_PREFIX))
		return NULL;
	char *file = g_build_filename("/sys/bus/acpi/devices", camera + strlen(ACPI_PREFIX), "path", NULL);
	char *path = NULL;
	if (g_file_get_contents(file, &path, NULL, NULL))
		g_strstrip(path);
	g_free(file);
	return path;
}

static char *camera_source(bool hal, int fps)
{
	if (!hal)
		return g_strdup_printf("libcamerasrc name=lib ! video/x-raw,width=%d,height=%d,framerate=%d/1 ! identity name=clean",
				       CAMERA_WIDTH, CAMERA_HEIGHT, fps);
	return g_strdup_printf("icamerasrc name=hal buffer-count=%d blc-area-mode=on ae-region=\"%d,%d,%d,%d,1;\" ! "
			       "video/x-raw,format=NV12,width=%d,height=%d,framerate=%d/1 ! identity name=clean",
			       HAL_BUFFERS, CAMERA_WIDTH / 2 - METERED_HALF_SIZE, CAMERA_HEIGHT / 2 - METERED_HALF_SIZE,
			       CAMERA_WIDTH / 2 + METERED_HALF_SIZE, CAMERA_HEIGHT / 2 + METERED_HALF_SIZE, CAMERA_WIDTH,
			       CAMERA_HEIGHT, fps);
}

static char *remote_source(bool gpu, int width, int height)
{
	const char *decoder = gpu && element_exists("vah264dec") ? "vah264dec compliance=flexible"
			      : element_exists("avdec_h264")       ? "avdec_h264"
							   : "openh264dec";
	char *upright = upright_caps(0, width, height);
	char *fit = gpu ? g_strdup_printf(" ! vapostproc add-borders=true ! capsfilter name=fitted caps=\"%s\"", upright)
			: g_strdup("");
	char *source = g_strdup_printf("appsrc name=feed is-live=true do-timestamp=true format=time "
				       "caps=\"video/x-h264,stream-format=byte-stream,alignment=au\" ! h264parse ! %s%s",
				       decoder, fit);
	g_free(upright);
	g_free(fit);
	return source;
}

static bool is_jpeg(guint32 format)
{
	return format == V4L2_PIX_FMT_MJPEG || format == V4L2_PIX_FMT_JPEG;
}

static int format_rank(guint32 format, bool effects)
{
	switch (format) {
	case V4L2_PIX_FMT_YUYV:
		return effects ? 2 : 3;
	case V4L2_PIX_FMT_NV12:
		return effects ? 3 : 2;
	case V4L2_PIX_FMT_MJPEG:
	case V4L2_PIX_FMT_JPEG:
		return 1;
	default:
		return 0;
	}
}

static int rate_rank(double fps)
{
	if (fps >= SMOOTH_FPS && fps <= FPS_DEFAULT + 0.5)
		return 2;
	return fps > FPS_DEFAULT ? 1 : 0;
}

static bool rate_better(double a, double b)
{
	int rank_a = rate_rank(a), rank_b = rate_rank(b);
	if (rank_a != rank_b)
		return rank_a > rank_b;
	return rank_a == 1 ? a < b : a > b;
}

static void consider_interval(struct mode *mode, guint32 num, guint32 den)
{
	if (!num || !den)
		return;
	double fps = (double)den / num;
	if (mode->fps > 0 && !rate_better(fps, mode->fps))
		return;
	mode->interval_num = num;
	mode->interval_den = den;
	mode->fps = fps;
}

static void find_rate(int fd, struct mode *mode)
{
	struct v4l2_frmivalenum interval = {
		.pixel_format = mode->format,
		.width = (guint32)mode->width,
		.height = (guint32)mode->height,
	};
	for (interval.index = 0; ioctl(fd, VIDIOC_ENUM_FRAMEINTERVALS, &interval) == 0; interval.index++) {
		if (interval.type == V4L2_FRMIVAL_TYPE_DISCRETE) {
			consider_interval(mode, interval.discrete.numerator, interval.discrete.denominator);
			continue;
		}
		struct v4l2_fract shortest = interval.stepwise.min, longest = interval.stepwise.max;
		consider_interval(mode, shortest.numerator, shortest.denominator);
		if (shortest.denominator && longest.denominator &&
			(double)shortest.numerator / shortest.denominator <= 1.0 / FPS_DEFAULT &&
			(double)longest.numerator / longest.denominator >= 1.0 / FPS_DEFAULT)
			consider_interval(mode, 1, FPS_DEFAULT);
		break;
	}
}

static bool mode_fits(const struct mode *mode, const struct pick *pick)
{
	return mode->width <= pick->most_width && mode->height <= pick->most_height;
}

static bool better_mode(const struct mode *a, const struct mode *b, const struct pick *pick)
{
	bool smooth_a = a->fps >= SMOOTH_FPS, smooth_b = b->fps >= SMOOTH_FPS;
	bool exact_a = smooth_a && a->width == pick->width && a->height == pick->height;
	bool exact_b = smooth_b && b->width == pick->width && b->height == pick->height;
	if (!pick->roomy && exact_a != exact_b)
		return exact_a;
	bool fits_a = mode_fits(a, pick), fits_b = mode_fits(b, pick);
	if (fits_a != fits_b)
		return fits_a;
	if (smooth_a != smooth_b)
		return smooth_a;
	if (!smooth_a && a->fps != b->fps)
		return a->fps > b->fps;
	long area_a = (long)a->width * a->height, area_b = (long)b->width * b->height;
	if (area_a != area_b)
		return fits_a ? area_a > area_b : area_a < area_b;
	int rank_a = format_rank(a->format, pick->effects), rank_b = format_rank(b->format, pick->effects);
	if (rank_a != rank_b)
		return rank_a > rank_b;
	return rate_better(a->fps, b->fps);
}

static void consider_size(int fd, guint32 format, int width, int height, struct pick *pick)
{
	if (width <= 0 || height <= 0)
		return;
	bool gpu_ready = is_jpeg(format) ? pick->large_jpeg : format == V4L2_PIX_FMT_NV12;
	if (!gpu_ready && (width > pick->width || height > pick->height) && pick->roomy)
		return;
	struct mode mode = { .format = format, .width = width, .height = height };
	find_rate(fd, &mode);
	if (!pick->found || better_mode(&mode, &pick->best, pick)) {
		pick->best = mode;
		pick->found = true;
	}
}

static int on_step(guint32 wanted, guint32 least, guint32 most, guint32 step)
{
	if (wanted < least)
		return -1;
	if (wanted > most)
		wanted = most;
	if (step > 1)
		wanted = least + (wanted - least) / step * step;
	return (int)wanted;
}

static void consider_range(int fd, guint32 format, const struct v4l2_frmsize_stepwise *range, struct pick *pick)
{
	int width = on_step((guint32)pick->width, range->min_width, range->max_width, range->step_width);
	int height = on_step((guint32)pick->height, range->min_height, range->max_height, range->step_height);
	if (width == pick->width && height == pick->height)
		consider_size(fd, format, width, height, pick);
	consider_size(fd, format, on_step((guint32)pick->most_width, range->min_width, range->max_width, range->step_width),
		      on_step((guint32)pick->most_height, range->min_height, range->max_height, range->step_height), pick);
}

static bool pick_mode(const char *device, struct pick *pick)
{
	int fd = open(device, O_RDWR | O_CLOEXEC);
	if (fd < 0) {
		fprintf(stderr, "mars-camera-stream: %s: %s\n", device, strerror(errno));
		return false;
	}
	struct v4l2_fmtdesc format = { .type = V4L2_BUF_TYPE_VIDEO_CAPTURE };
	for (format.index = 0; ioctl(fd, VIDIOC_ENUM_FMT, &format) == 0; format.index++) {
		if (!format_rank(format.pixelformat, pick->effects))
			continue;
		struct v4l2_frmsizeenum size = { .pixel_format = format.pixelformat };
		for (size.index = 0; ioctl(fd, VIDIOC_ENUM_FRAMESIZES, &size) == 0; size.index++) {
			if (size.type == V4L2_FRMSIZE_TYPE_DISCRETE) {
				consider_size(fd, format.pixelformat, (int)size.discrete.width, (int)size.discrete.height, pick);
				continue;
			}
			consider_range(fd, format.pixelformat, &size.stepwise, pick);
			break;
		}
	}
	close(fd);
	return pick->found;
}

static char *mode_caps(const struct mode *mode)
{
	const char *media = is_jpeg(mode->format) ? "image/jpeg" : "video/x-raw";
	const char *format = is_jpeg(mode->format)                ? ""
				 : mode->format == V4L2_PIX_FMT_NV12 ? ",format=NV12"
									 : ",format=YUY2";
	if (!mode->interval_num)
		return g_strdup_printf("%s%s,width=%d,height=%d", media, format, mode->width, mode->height);
	return g_strdup_printf("%s%s,width=%d,height=%d,framerate=%u/%u", media, format, mode->width, mode->height,
				   mode->interval_den, mode->interval_num);
}

static char *usb_source(const char *device, const struct mode *mode, int width, int height, bool effects, bool gpu,
			bool gpu_finishes)
{
	bool jpeg = is_jpeg(mode->format);
	bool va = gpu && jpeg && element_exists("vajpegdec");
	char *caps = mode_caps(mode);
	char *source;
	if (effects) {
		const char *to_nv12 = mode->format == V4L2_PIX_FMT_NV12 ? ""
					  : !jpeg ? " ! videoconvert ! video/x-raw,format=NV12"
					  : va    ? " ! jpegparse ! vajpegdec ! vapostproc ! video/x-raw,format=NV12"
						  : " ! jpegparse ! jpegdec ! videoconvert ! video/x-raw,format=NV12";
		source = g_strdup_printf("v4l2src device=\"%s\" ! %s%s ! identity name=clean", device, caps, to_nv12);
	} else if (mode->format == V4L2_PIX_FMT_YUYV && mode->width == width && mode->height == height) {
		source = g_strdup_printf("v4l2src device=\"%s\" ! %s", device, caps);
	} else {
		const char *to_yuy2 = !jpeg ? "videoconvertscale add-borders=true"
					  : va && gpu_finishes
						? "jpegparse ! vajpegdec ! vapostproc add-borders=true"
					  : va  ? "jpegparse ! vajpegdec ! vapostproc ! video/x-raw,format=NV12 ! videoconvertscale add-borders=true"
						: "jpegparse ! jpegdec ! videoconvertscale add-borders=true";
		source = g_strdup_printf("v4l2src device=\"%s\" ! %s ! %s ! video/x-raw,format=YUY2,width=%d,height=%d", device,
					 caps, to_yuy2, width, height);
	}
	g_free(caps);
	return source;
}

static void append_sight(GString *description, const struct plan *p)
{
	int width, height;
	framer_sight_size(p->work_width, p->work_height, &width, &height);
	g_string_append_printf(description,
		" camera. ! valve name=sight_gate drop=true ! queue leaky=downstream max-size-buffers=1 ! vapostproc ! "
		"video/x-raw,format=NV12,width=%d,height=%d ! appsink name=sight drop=true max-buffers=1 sync=false async=false",
		width, height);
}

static char *pipeline_description(const struct plan *p)
{
	const char *branch = "queue max-size-buffers=2";
	const char *out = "fakesink name=out signal-handoffs=true sync=false";
	const char *plain = "camera";
	GString *description = g_string_new(p->source);
	if (p->effects && p->gpu) {
		const char *look = p->gpu_finishes ? "" : "vapostproc ! video/x-raw,format=NV12 ! videobalance name=balance ! ";
		const char *written = p->gpu_finishes ? "vapostproc" : "videoconvertscale";
		char *framed_size = p->framed ? g_strdup_printf(",width=%d,height=%d", p->width, p->height) : g_strdup("");
		g_string_append_printf(description,
			" ! vapostproc name=turn %svideo-direction=%s ! "
			"video/x-raw(memory:VAMemory),format=NV12,width=%d,height=%d,pixel-aspect-ratio=1/1 ! tee name=camera "
			"camera. ! %s ! vapostproc name=post%s ! video/x-raw(memory:VAMemory),format=NV12%s ! %stee name=looked "
			"looked. ! %s ! %s ! video/x-raw,format=YUY2,width=%d,height=%d ! %s",
			p->turn_options, p->turn, p->work_width, p->work_height, branch,
			p->framed ? " disable-passthrough=true" : "", framed_size, look, branch, written, p->width, p->height, out);
		g_free(framed_size);
	} else if (p->effects) {
		g_string_append_printf(description,
			" ! videoflip name=turn video-direction=%s ! videoconvertscale add-borders=true ! "
			"video/x-raw,format=I420,width=%d,height=%d,pixel-aspect-ratio=1/1 ! tee name=camera "
			"camera. ! %s ! videobalance name=balance ! tee name=looked "
			"looked. ! %s ! videoconvertscale ! video/x-raw,format=YUY2,width=%d,height=%d ! %s",
			p->turn, p->work_width, p->work_height, branch, branch, p->width, p->height, out);
	} else if (p->preview_socket) {
		g_string_append_printf(description, " ! tee name=looked looked. ! %s ! %s", branch, out);
		plain = "looked";
	} else {
		g_string_append_printf(description, " ! %s", out);
	}
	if (p->effects && p->framed)
		append_sight(description, p);
	if (p->preview_socket) {
		char *picture = p->gpu ? g_strdup_printf("vapostproc ! video/x-raw(memory:VAMemory),format=NV12,width=%d,height=%d",
							 PREVIEW_WIDTH, PREVIEW_HEIGHT)
				       : g_strdup_printf("videoconvertscale ! video/x-raw,format=NV12,width=%d,height=%d",
							 PREVIEW_WIDTH, PREVIEW_HEIGHT);
		g_string_append_printf(description,
			" %s. ! %s name=plain_branch ! valve name=plain_gate drop=true ! %s ! stack.sink_0 "
			"looked. ! %s name=look_branch ! valve name=look_gate drop=true ! %s ! stack.sink_1 "
			"%s name=stack start-time-selection=first sink_1::ypos=%d ! "
			"video/x-raw,format=NV12,width=%d,height=%d,framerate=%s ! "
			"shmsink name=preview socket-path=\"%s\" wait-for-connection=false enable-last-sample=false sync=false async=false",
			plain, branch, picture, branch, picture, p->gpu ? "vacompositor" : "compositor", PREVIEW_HEIGHT,
			PREVIEW_WIDTH, 2 * PREVIEW_HEIGHT, p->rate, p->preview_socket);
		g_free(picture);
	}
	return g_string_free(description, FALSE);
}

static void share_preview_memory(const char *preview_socket)
{
	char *folder = g_path_get_dirname(preview_socket);
	char acl[1024];
	ssize_t size = getxattr(folder, "system.posix_acl_default", acl, sizeof(acl));
	g_free(folder);
	if (size <= 0)
		return;
	DIR *fds = opendir("/proc/self/fd");
	if (!fds)
		return;
	struct dirent *entry;
	while ((entry = readdir(fds))) {
		char fd_path[300], target[256];
		snprintf(fd_path, sizeof(fd_path), "/proc/self/fd/%s", entry->d_name);
		ssize_t length = readlink(fd_path, target, sizeof(target) - 1);
		if (length <= 0)
			continue;
		target[length] = '\0';
		if (g_str_has_prefix(target, SHM_AREA_PREFIX) &&
			fsetxattr(atoi(entry->d_name), "system.posix_acl_access", acl, (size_t)size, 0) < 0)
			perror("mars-camera-stream: sharing the preview");
	}
	closedir(fds);
}

static void loopback_size(int *width, int *height)
{
	*width = CAMERA_WIDTH;
	*height = CAMERA_HEIGHT;
	struct v4l2_format format = { .type = V4L2_BUF_TYPE_VIDEO_OUTPUT };
	if (ioctl(CAMERA_FRAMES_FD, VIDIOC_G_FMT, &format) < 0 || format.fmt.pix.pixelformat != V4L2_PIX_FMT_YUYV ||
		!format.fmt.pix.width || !format.fmt.pix.height)
		return;
	*width = (int)format.fmt.pix.width;
	*height = (int)format.fmt.pix.height;
}

static void follow_preview_gates_locked(struct stream *s)
{
	if (!s->plain_gate || !s->look_gate)
		return;
	bool open = s->gate_open && s->preview_clients > 0 && !g_atomic_int_get(&s->preview.broken);
	g_object_set(s->plain_gate, "drop", !open, NULL);
	g_object_set(s->look_gate, "drop", !open, NULL);
}

static void break_preview(struct stream *s, const char *why)
{
	fprintf(stderr, "mars-camera-stream: the preview stopped (%s); the camera goes on without it\n", why);
	g_mutex_lock(&s->gate_lock);
	follow_preview_gates_locked(s);
	g_mutex_unlock(&s->gate_lock);
}

static void break_sight(struct stream *s, const char *why)
{
	framer_broken(s->framer, why);
}

static void break_branch(struct fence *fence, const char *why)
{
	if (g_atomic_int_compare_and_exchange(&fence->broken, 0, 1))
		fence->broke(fence->stream, why);
}

static GstPadProbeReturn on_fenced_frame(GstPad *pad, GstPadProbeInfo *info, gpointer data)
{
	struct fence *fence = data;
	if (g_atomic_int_get(&fence->broken))
		return GST_PAD_PROBE_DROP;
	GstPad *peer = gst_pad_get_peer(pad);
	if (!peer)
		return GST_PAD_PROBE_DROP;
	GstFlowReturn flow = GST_PAD_PROBE_INFO_TYPE(info) & GST_PAD_PROBE_TYPE_BUFFER_LIST
				     ? gst_pad_chain_list(peer, GST_PAD_PROBE_INFO_BUFFER_LIST(info))
				     : gst_pad_chain(peer, GST_PAD_PROBE_INFO_BUFFER(info));
	gst_object_unref(peer);
	GST_PAD_PROBE_INFO_DATA(info) = NULL;
	if (flow < GST_FLOW_EOS)
		break_branch(fence, gst_flow_get_name(flow));
	GST_PAD_PROBE_INFO_FLOW_RETURN(info) = GST_FLOW_OK;
	return GST_PAD_PROBE_HANDLED;
}

static void on_preview_client(GstElement *sink, gint client, gpointer data)
{
	(void)sink;
	(void)client;
	struct stream *s = data;
	g_mutex_lock(&s->gate_lock);
	s->preview_clients++;
	follow_preview_gates_locked(s);
	g_mutex_unlock(&s->gate_lock);
}

static void on_preview_client_gone(GstElement *sink, gint client, gpointer data)
{
	(void)sink;
	(void)client;
	struct stream *s = data;
	g_mutex_lock(&s->gate_lock);
	if (s->preview_clients > 0)
		s->preview_clients--;
	follow_preview_gates_locked(s);
	g_mutex_unlock(&s->gate_lock);
}

enum shm_command_type { SHM_NEW_AREA = 1, SHM_NEW_BUFFER = 3, SHM_ACK_BUFFER = 4 };

struct shm_command {
	unsigned int type;
	int area_id;
	union {
		struct {
			size_t size;
			unsigned int path_size;
		} new_area;
		struct {
			unsigned long offset;
			unsigned long size;
		} buffer;
		struct {
			unsigned long offset;
		} ack;
	} payload;
};

struct held_frame {
	int area_id;
	unsigned long offset;
	guint64 number;
};

struct viewer {
	GPtrArray *viewers;
	int client;
	int sink;
	guint client_watch;
	guint sink_watch;
	bool greeted;
	bool leaving;
	struct shm_command down;
	gsize down_length;
	gsize path_left;
	struct shm_command up;
	gsize up_length;
	struct held_frame held[PREVIEW_HELD_MOST];
	int held_count;
	guint64 sent;
};

static void viewer_free(struct viewer *v)
{
	g_ptr_array_remove_fast(v->viewers, v);
	if (v->client_watch)
		g_source_remove(v->client_watch);
	g_source_remove(v->sink_watch);
	if (v->client >= 0)
		close(v->client);
	close(v->sink);
	g_free(v);
}

static void viewer_leave(struct viewer *v)
{
	if (v->client >= 0) {
		g_source_remove(v->client_watch);
		v->client_watch = 0;
		close(v->client);
		v->client = -1;
	}
	v->leaving = true;
	if (v->greeted)
		viewer_free(v);
}

static void hang_up_viewers(struct stream *s)
{
	for (guint i = s->viewers->len; i-- > 0;) {
		struct viewer *v = g_ptr_array_index(s->viewers, i);
		if (!v->leaving)
			viewer_leave(v);
	}
}

static bool viewer_hold(struct viewer *v, const struct shm_command *command)
{
	v->sent++;
	if (v->held_count == PREVIEW_HELD_MOST ||
	    (v->held_count > 0 && v->sent - v->held[0].number >= PREVIEW_HELD_MOST))
		return false;
	v->held[v->held_count++] =
		(struct held_frame){ .area_id = command->area_id, .offset = command->payload.buffer.offset, .number = v->sent };
	return true;
}

static bool viewer_let_go(struct viewer *v, const struct shm_command *ack)
{
	for (int i = 0; i < v->held_count; i++) {
		if (v->held[i].area_id != ack->area_id || v->held[i].offset != ack->payload.ack.offset)
			continue;
		memmove(&v->held[i], &v->held[i + 1], (size_t)(v->held_count - i - 1) * sizeof(v->held[0]));
		v->held_count--;
		return true;
	}
	return false;
}

static bool viewer_heard_sink(struct viewer *v, const guint8 *bytes, gsize length)
{
	while (length > 0) {
		if (v->path_left > 0) {
			gsize step = MIN(v->path_left, length);
			v->path_left -= step;
			bytes += step;
			length -= step;
			v->greeted = v->greeted || v->path_left == 0;
			continue;
		}
		gsize step = MIN(sizeof(v->down) - v->down_length, length);
		memcpy((guint8 *)&v->down + v->down_length, bytes, step);
		v->down_length += step;
		bytes += step;
		length -= step;
		if (v->down_length < sizeof(v->down))
			break;
		v->down_length = 0;
		if (v->down.type == SHM_NEW_AREA) {
			v->path_left = v->down.payload.new_area.path_size;
			v->greeted = v->greeted || v->path_left == 0;
		} else if (v->down.type == SHM_NEW_BUFFER && !viewer_hold(v, &v->down)) {
			return false;
		}
	}
	return true;
}

static bool viewer_heard_client(struct viewer *v, const guint8 *bytes, gsize length)
{
	while (length > 0) {
		gsize step = MIN(sizeof(v->up) - v->up_length, length);
		memcpy((guint8 *)&v->up + v->up_length, bytes, step);
		v->up_length += step;
		bytes += step;
		length -= step;
		if (v->up_length < sizeof(v->up))
			break;
		v->up_length = 0;
		if (v->up.type != SHM_ACK_BUFFER || !viewer_let_go(v, &v->up) ||
		    send(v->sink, &v->up, sizeof(v->up), MSG_DONTWAIT | MSG_NOSIGNAL) != (ssize_t)sizeof(v->up))
			return false;
	}
	return true;
}

static gboolean on_viewer_sink(gint fd, GIOCondition condition, gpointer data)
{
	(void)condition;
	struct viewer *v = data;
	guint8 bytes[RELAY_CHUNK];
	ssize_t got = recv(fd, bytes, sizeof(bytes), MSG_DONTWAIT);
	if (got < 0 && (errno == EINTR || errno == EAGAIN))
		return G_SOURCE_CONTINUE;
	if (got <= 0) {
		viewer_free(v);
		return G_SOURCE_CONTINUE;
	}
	bool kept = viewer_heard_sink(v, bytes, (gsize)got);
	if (v->leaving) {
		if (v->greeted)
			viewer_free(v);
	} else if (!kept) {
		fprintf(stderr, "mars-camera-stream: a preview viewer held %d frames; it was let go\n", PREVIEW_HELD_MOST);
		viewer_leave(v);
	} else if (send(v->client, bytes, (size_t)got, MSG_DONTWAIT | MSG_NOSIGNAL) != got) {
		viewer_leave(v);
	}
	return G_SOURCE_CONTINUE;
}

static gboolean on_viewer_client(gint fd, GIOCondition condition, gpointer data)
{
	(void)condition;
	struct viewer *v = data;
	guint8 bytes[RELAY_CHUNK];
	ssize_t got = recv(fd, bytes, sizeof(bytes), MSG_DONTWAIT);
	if (got < 0 && (errno == EINTR || errno == EAGAIN))
		return G_SOURCE_CONTINUE;
	if (got <= 0 || !viewer_heard_client(v, bytes, (gsize)got))
		viewer_leave(v);
	return G_SOURCE_CONTINUE;
}

static gboolean on_viewer_knock(gint fd, GIOCondition condition, gpointer data)
{
	(void)condition;
	struct stream *s = data;
	int client = accept4(fd, NULL, NULL, SOCK_CLOEXEC | SOCK_NONBLOCK);
	if (client < 0)
		return G_SOURCE_CONTINUE;
	struct sockaddr_un address = { .sun_family = AF_UNIX };
	g_strlcpy(address.sun_path, s->preview_sink, sizeof(address.sun_path));
	int sink = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
	if (sink < 0 || connect(sink, (struct sockaddr *)&address, sizeof(address)) < 0) {
		if (sink >= 0)
			close(sink);
		close(client);
		return G_SOURCE_CONTINUE;
	}
	struct viewer *v = g_new0(struct viewer, 1);
	v->viewers = s->viewers;
	g_ptr_array_add(s->viewers, v);
	v->client = client;
	v->sink = sink;
	v->client_watch = g_unix_fd_add(client, G_IO_IN | G_IO_HUP | G_IO_ERR, on_viewer_client, v);
	v->sink_watch = g_unix_fd_add(sink, G_IO_IN | G_IO_HUP | G_IO_ERR, on_viewer_sink, v);
	return G_SOURCE_CONTINUE;
}

static bool listen_for_viewers(struct stream *s, const char *path)
{
	struct sockaddr_un address = { .sun_family = AF_UNIX };
	int door = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
	if (door < 0 || g_strlcpy(address.sun_path, path, sizeof(address.sun_path)) >= sizeof(address.sun_path) ||
	    bind(door, (struct sockaddr *)&address, sizeof(address)) < 0) {
		perror("mars-camera-stream: the preview socket");
		if (door >= 0)
			close(door);
		return false;
	}
	if (chmod(path, PREVIEW_PERMS) < 0 || listen(door, PREVIEW_KNOCKS) < 0) {
		perror("mars-camera-stream: the preview socket");
		close(door);
		unlink(path);
		return false;
	}
	g_unix_fd_add(door, G_IO_IN, on_viewer_knock, s);
	return true;
}

static GstPadProbeReturn on_clean_frame(GstPad *pad, GstPadProbeInfo *info, gpointer data)
{
	struct stream *s = data;
	gint percent = g_atomic_int_get(&s->denoise_percent);
	if (!s->frame_info_known) {
		GstCaps *caps = gst_pad_get_current_caps(pad);
		if (!caps)
			return GST_PAD_PROBE_OK;
		s->frame_info_known = true;
		if (__builtin_cpu_supports("x86-64-v3") && gst_video_info_from_caps(&s->frame_info, caps) &&
		    GST_VIDEO_INFO_FORMAT(&s->frame_info) == GST_VIDEO_FORMAT_NV12)
			s->denoiser = denoiser_new(GST_VIDEO_INFO_WIDTH(&s->frame_info), GST_VIDEO_INFO_HEIGHT(&s->frame_info));
		gst_caps_unref(caps);
	}
	if (!s->denoiser)
		return GST_PAD_PROBE_OK;
	if (percent <= 0) {
		denoiser_forget(s->denoiser);
		return GST_PAD_PROBE_OK;
	}
	GstBuffer *buffer = gst_buffer_make_writable(GST_PAD_PROBE_INFO_BUFFER(info));
	GST_PAD_PROBE_INFO_DATA(info) = buffer;
	GstVideoFrame frame;
	if (!gst_video_frame_map(&frame, &s->frame_info, buffer, GST_MAP_READWRITE))
		return GST_PAD_PROBE_OK;
	struct nv12 picture = {
		.y = GST_VIDEO_FRAME_PLANE_DATA(&frame, 0),
		.uv = GST_VIDEO_FRAME_PLANE_DATA(&frame, 1),
		.width = GST_VIDEO_FRAME_WIDTH(&frame),
		.height = GST_VIDEO_FRAME_HEIGHT(&frame),
		.stride_y = GST_VIDEO_FRAME_PLANE_STRIDE(&frame, 0),
		.stride_uv = GST_VIDEO_FRAME_PLANE_STRIDE(&frame, 1),
	};
	denoiser_run(s->denoiser, &picture, percent / 100.0);
	gst_video_frame_unmap(&frame);
	return GST_PAD_PROBE_OK;
}

static void tell(const char *word, const char *detail)
{
	char line[64];
	int length = snprintf(line, sizeof(line), detail ? "%s %s\n" : "%s\n", word, detail);
	if (write(CAMERA_READY_FD, line, (size_t)length) < 0 && errno != EBADF && errno != EPIPE)
		perror("mars-camera-stream: telling the monitor");
}

static bool write_all(int fd, const guint8 *data, gsize size, bool from_start)
{
	gsize done = 0;
	while (done < size) {
		ssize_t wrote = from_start ? pwrite(fd, data + done, size - done, (off_t)done)
					   : write(fd, data + done, size - done);
		if (wrote < 0 && errno == EINTR)
			continue;
		if (wrote <= 0)
			return false;
		done += (gsize)wrote;
	}
	return true;
}

static bool put_frame(struct stream *s, int fd, GstBuffer *buffer, bool from_start)
{
	GstVideoFrame frame;
	if (!s->out_known || !gst_video_frame_map(&frame, &s->out_info, buffer, GST_MAP_READ))
		return false;
	if (GST_VIDEO_FRAME_WIDTH(&frame) != s->width || GST_VIDEO_FRAME_HEIGHT(&frame) != s->height) {
		gst_video_frame_unmap(&frame);
		return false;
	}
	const guint8 *data = GST_VIDEO_FRAME_PLANE_DATA(&frame, 0);
	gsize stride = (gsize)GST_VIDEO_FRAME_PLANE_STRIDE(&frame, 0);
	gsize row = (gsize)s->width * 2;
	if (stride != row) {
		if (!s->packed)
			s->packed = g_malloc(s->frame_size);
		for (gsize y = 0; y < (gsize)s->height; y++)
			memcpy(s->packed + y * row, data + y * stride, row);
		data = s->packed;
	}
	bool written = write_all(fd, data, s->frame_size, from_start);
	gst_video_frame_unmap(&frame);
	return written;
}

static void show_locked(struct stream *s, GstBuffer *buffer)
{
	if (put_frame(s, CAMERA_FRAMES_FD, buffer, false)) {
		gst_buffer_replace(&s->shown, buffer);
		s->last_write = g_get_monotonic_time();
	}
}

static void on_frame(GstElement *sink, GstBuffer *buffer, GstPad *pad, gpointer data)
{
	(void)sink;
	struct stream *s = data;
	if (!s->out_known) {
		GstCaps *caps = gst_pad_get_current_caps(pad);
		if (!caps)
			return;
		s->out_known = gst_video_info_from_caps(&s->out_info, caps);
		gst_caps_unref(caps);
	}
	g_mutex_lock(&s->gate_lock);
	if (s->gate_open) {
		show_locked(s, buffer);
	} else {
		gst_buffer_replace(&s->waiting, buffer);
		tell(CAMERA_SAID_READY, s->source_name);
	}
	g_mutex_unlock(&s->gate_lock);
}

static void open_gate(struct stream *s)
{
	g_mutex_lock(&s->gate_lock);
	s->gate_open = true;
	follow_preview_gates_locked(s);
	if (s->waiting)
		show_locked(s, s->waiting);
	gst_buffer_replace(&s->waiting, NULL);
	g_mutex_unlock(&s->gate_lock);
}

static void close_gate(struct stream *s)
{
	g_mutex_lock(&s->gate_lock);
	bool held = s->shown && put_frame(s, CAMERA_HELD_FD, s->shown, true);
	s->gate_open = false;
	follow_preview_gates_locked(s);
	gst_buffer_replace(&s->shown, NULL);
	gst_buffer_replace(&s->waiting, NULL);
	g_mutex_unlock(&s->gate_lock);
	tell(held ? CAMERA_SAID_HELD : CAMERA_SAID_SHUT, NULL);
}

static void finish(struct stream *s, int exit_code)
{
	close_gate(s);
	s->exit_code = exit_code;
	g_main_loop_quit(s->loop);
}

static gboolean on_gate(gint fd, GIOCondition condition, gpointer data)
{
	(void)condition;
	struct stream *s = data;
	char said[16];
	ssize_t got = read(fd, said, sizeof(said));
	if (got < 0 && (errno == EINTR || errno == EAGAIN))
		return G_SOURCE_CONTINUE;
	if (got <= 0) {
		finish(s, 0);
		return G_SOURCE_REMOVE;
	}
	for (ssize_t i = 0; i < got; i++) {
		if (said[i] == CAMERA_GATE_OPEN)
			open_gate(s);
		else if (said[i] == CAMERA_GATE_CLOSE)
			close_gate(s);
		else if (said[i] == CAMERA_GATE_SHARE && s->preview_path)
			share_preview_memory(s->preview_path);
		else if (said[i] == CAMERA_GATE_HANG_UP)
			hang_up_viewers(s);
	}
	return G_SOURCE_CONTINUE;
}

static gboolean on_hold_tick(gpointer data)
{
	struct stream *s = data;
	g_mutex_lock(&s->gate_lock);
	if (s->gate_open && s->shown && g_get_monotonic_time() - s->last_write >= HOLD_AFTER_US)
		show_locked(s, s->shown);
	g_mutex_unlock(&s->gate_lock);
	return G_SOURCE_CONTINUE;
}

static void push_unit(struct stream *s, const guint8 *unit, gsize length)
{
	int rotation = unit[1] | unit[2] << 8;
	if (rotation != s->rotation)
		turn_to(s, rotation);
	GstBuffer *buffer = gst_buffer_new_memdup(unit + CAMERA_AU_HEADER_SIZE, length - CAMERA_AU_HEADER_SIZE);
	if (!(unit[0] & CAMERA_KEYFRAME_BIT))
		GST_BUFFER_FLAG_SET(buffer, GST_BUFFER_FLAG_DELTA_UNIT);
	GstFlowReturn flow;
	g_signal_emit_by_name(s->feed, "push-buffer", buffer, &flow);
	gst_buffer_unref(buffer);
}

static gboolean on_feed(gint fd, GIOCondition condition, gpointer data)
{
	(void)condition;
	struct stream *s = data;
	if (s->inbox_size - s->inbox_length < FEED_READ_SIZE) {
		s->inbox_size = s->inbox_length + FEED_READ_SIZE;
		s->inbox = g_realloc(s->inbox, s->inbox_size);
	}
	ssize_t got = read(fd, s->inbox + s->inbox_length, s->inbox_size - s->inbox_length);
	if (got < 0 && (errno == EINTR || errno == EAGAIN))
		return G_SOURCE_CONTINUE;
	if (got <= 0) {
		finish(s, 0);
		return G_SOURCE_REMOVE;
	}
	s->inbox_length += (gsize)got;
	gsize used = 0;
	while (s->inbox_length - used >= 4) {
		const guint8 *head = s->inbox + used;
		gsize length = head[0] | head[1] << 8 | head[2] << 16 | (gsize)head[3] << 24;
		if (length <= CAMERA_AU_HEADER_SIZE || length > MOST_UNIT) {
			fprintf(stderr, "mars-camera-stream: a broken unit from the monitor\n");
			finish(s, 1);
			return G_SOURCE_REMOVE;
		}
		if (s->inbox_length - used < 4 + length)
			break;
		push_unit(s, head + 4, length);
		used += 4 + length;
	}
	memmove(s->inbox, s->inbox + used, s->inbox_length - used);
	s->inbox_length -= used;
	if (s->inbox_size > FEED_INBOX_KEEP && s->inbox_length + FEED_READ_SIZE <= FEED_INBOX_KEEP) {
		s->inbox_size = FEED_INBOX_KEEP;
		s->inbox = g_realloc(s->inbox, s->inbox_size);
	}
	return G_SOURCE_CONTINUE;
}

static bool fenced(const struct fence *fence, GstMessage *message)
{
	return fence->parts && g_ptr_array_find(fence->parts, GST_MESSAGE_SRC(message), NULL);
}

static gboolean on_bus(GstBus *bus, GstMessage *message, gpointer data)
{
	(void)bus;
	struct stream *s = data;
	if (GST_MESSAGE_TYPE(message) == GST_MESSAGE_ERROR) {
		GError *error = NULL;
		gst_message_parse_error(message, &error, NULL);
		if (fenced(&s->preview, message)) {
			break_branch(&s->preview, error->message);
		} else if (fenced(&s->sight, message)) {
			break_branch(&s->sight, error->message);
		} else {
			fprintf(stderr, "mars-camera-stream: %s\n", error->message);
			finish(s, 1);
		}
		g_error_free(error);
	} else if (GST_MESSAGE_TYPE(message) == GST_MESSAGE_EOS) {
		finish(s, 1);
	}
	return G_SOURCE_CONTINUE;
}

static gboolean on_terminate(gpointer data)
{
	finish(data, 0);
	return G_SOURCE_REMOVE;
}

static void watch_clean_frames(struct stream *s)
{
	GstElement *clean = named(s->pipeline, "clean");
	if (!clean)
		return;
	GstPad *pad = gst_element_get_static_pad(clean, "sink");
	gst_pad_add_probe(pad, GST_PAD_PROBE_TYPE_BUFFER, on_clean_frame, s, NULL);
	gst_object_unref(pad);
	gst_object_unref(clean);
}

static void watch_output(struct stream *s)
{
	GstElement *out = named(s->pipeline, "out");
	g_signal_connect(out, "handoff", G_CALLBACK(on_frame), s);
	gst_object_unref(out);
}

static void watch_preview_clients(struct stream *s)
{
	GstElement *preview = named(s->pipeline, "preview");
	if (!preview)
		return;
	g_signal_connect(preview, "client-connected", G_CALLBACK(on_preview_client), s);
	g_signal_connect(preview, "client-disconnected", G_CALLBACK(on_preview_client_gone), s);
	gst_object_unref(preview);
}

static void gather_downstream(GstElement *element, GPtrArray *parts)
{
	if (g_ptr_array_find(parts, element, NULL))
		return;
	g_ptr_array_add(parts, element);
	GstIterator *pads = gst_element_iterate_src_pads(element);
	GValue item = G_VALUE_INIT;
	while (gst_iterator_next(pads, &item) == GST_ITERATOR_OK) {
		GstPad *peer = gst_pad_get_peer(g_value_get_object(&item));
		GstElement *next = peer ? gst_pad_get_parent_element(peer) : NULL;
		if (next) {
			gather_downstream(next, parts);
			gst_object_unref(next);
		}
		if (peer)
			gst_object_unref(peer);
		g_value_reset(&item);
	}
	g_value_unset(&item);
	gst_iterator_free(pads);
}

static void fence_branch(struct stream *s, struct fence *fence, const char *entry, branch_broke broke)
{
	GstElement *branch = named(s->pipeline, entry);
	if (!branch)
		return;
	fence->stream = s;
	fence->broke = broke;
	if (!fence->parts)
		fence->parts = g_ptr_array_new();
	gather_downstream(branch, fence->parts);
	GstPad *pad = gst_element_get_static_pad(branch, "sink");
	GstPad *feeder = gst_pad_get_peer(pad);
	if (feeder) {
		gst_pad_add_probe(feeder, GST_PAD_PROBE_TYPE_BUFFER | GST_PAD_PROBE_TYPE_BUFFER_LIST, on_fenced_frame, fence,
				  NULL);
		gst_object_unref(feeder);
	}
	gst_object_unref(pad);
	gst_object_unref(branch);
}

static bool still_ours(const char *path, const struct stat *made)
{
	struct stat now;
	return made->st_ino && stat(path, &now) == 0 && now.st_ino == made->st_ino && now.st_dev == made->st_dev;
}

static void remove_sink_folder(const char *folder)
{
	if (folder)
		rmdir(folder);
}

static bool read_options(int argc, char **argv, struct options *o)
{
	for (int i = 1; i + 1 < argc; i += 2) {
		const char *name = argv[i], *value = argv[i + 1];
		if (strcmp(name, "--camera") == 0) {
			o->camera = value;
		} else if (strcmp(name, "--conf") == 0) {
			o->conf = value;
		} else if (strcmp(name, "--device") == 0) {
			o->device = value;
		} else if (strcmp(name, "--preview") == 0) {
			o->preview = value;
		} else if (strcmp(name, "--kind") == 0) {
			if (!kind_from_name(value, &o->kind))
				return false;
			o->kind_known = true;
		} else {
			return false;
		}
	}
	return argc % 2 == 1 && o->camera && o->conf && o->kind_known && (o->kind != USB || o->device);
}

static void name_libcamera_sensor(struct stream *s, const char *camera)
{
	GstElement *lib = named(s->pipeline, "lib");
	if (!lib)
		return;
	char *path = firmware_path(camera);
	if (path && *path)
		g_object_set(lib, "camera-name", path, NULL);
	g_free(path);
	gst_object_unref(lib);
}

static void set_preview_perms(struct stream *s)
{
	GstElement *preview = named(s->pipeline, "preview");
	if (!preview)
		return;
	g_object_set(preview, "perms", (guint)PREVIEW_PERMS, NULL);
	gst_object_unref(preview);
}

int main(int argc, char **argv)
{
	gst_init(&argc, &argv);
	struct options options = { 0 };
	if (!read_options(argc, argv, &options)) {
		fprintf(stderr, "usage: mars-camera-stream --camera KEY --kind builtin|usb|link --conf PATH "
				"[--device /dev/videoN] [--preview PATH]\n");
		return 2;
	}
	struct stream s = { .exit_code = 0, .kind = options.kind };
	g_mutex_init(&s.gate_lock);
	s.config_path = options.conf;
	s.preview_path = options.preview;
	s.viewers = g_ptr_array_new();
	s.config_file = g_file_new_for_path(options.conf);
	s.choices = read_choices(options.conf, options.kind);
	loopback_size(&s.width, &s.height);
	s.frame_size = (gsize)s.width * (gsize)s.height * 2;
	bool hal = options.kind == BUILTIN && hal_available();
	s.source_name = options.kind == LINK ? "remote" : options.kind == USB ? "v4l2" : hal ? "intel" : "libcamera";
	s.gpu = va_works();
	s.gpu_finishes = s.gpu && va_finishes();
	fprintf(stderr, "mars-camera-stream %s: %s\n", options.camera,
		s.gpu ? "drawing on the GPU (VA-API)" : "drawing on the processor: VA-API can't turn and stack pictures here");

	char *sink_folder = NULL;
	if (options.preview) {
		unlink(options.preview);
		GError *folder_error = NULL;
		sink_folder = g_dir_make_tmp("mars-camera-preview-XXXXXX", &folder_error);
		if (sink_folder) {
			s.preview_sink = g_build_filename(sink_folder, "socket", NULL);
		} else {
			fprintf(stderr, "mars-camera-stream: the preview has no private folder (%s); the camera goes on without it\n",
				folder_error->message);
			g_error_free(folder_error);
			options.preview = s.preview_path = NULL;
		}
	}

	char *source;
	const char *turn_options = "add-borders=true ";
	bool effects = true;
	bool face_model = access(CAMERA_FACE_MODEL, R_OK) == 0;
	s.can_frame = s.gpu && face_model;
	int capture_width = s.width, capture_height = s.height;
	char rate[32];
	snprintf(rate, sizeof(rate), "%d/1", FPS_DEFAULT);
	if (options.kind == BUILTIN) {
		s.rotation = hal && sensor_rotation() == 180 ? 180 : 0;
		source = camera_source(hal, s.choices.fps);
		turn_options = "";
		capture_width = CAMERA_WIDTH;
		capture_height = CAMERA_HEIGHT;
		snprintf(rate, sizeof(rate), "%d/1", s.choices.fps);
	} else if (options.kind == LINK) {
		source = remote_source(s.gpu, s.width, s.height);
		turn_options = "";
	} else {
		bool roomy = s.choices.effects && s.choices.framing && s.can_frame;
		struct pick pick = {
			.width = s.width,
			.height = s.height,
			.most_width = roomy ? (int)(s.width * FRAMING_ROOM_MOST) : CAMERA_WIDTH,
			.most_height = roomy ? (int)(s.height * FRAMING_ROOM_MOST) : CAMERA_HEIGHT,
			.effects = s.choices.effects,
			.roomy = roomy,
			.large_jpeg = element_exists("vajpegdec"),
		};
		if (!pick_mode(options.device, &pick)) {
			fprintf(stderr, "mars-camera-stream: %s offers no picture we can use\n", options.device);
			remove_sink_folder(sink_folder);
			return 1;
		}
		guint32 fourcc = pick.best.format;
		fprintf(stderr, "mars-camera-stream %s: %c%c%c%c %dx%d at %.2f fps, written as %dx%d\n", options.camera,
			(int)(fourcc & 0xff), (int)(fourcc >> 8 & 0xff), (int)(fourcc >> 16 & 0xff), (int)(fourcc >> 24), pick.best.width,
			pick.best.height, pick.best.fps, s.width, s.height);
		source = usb_source(options.device, &pick.best, s.width, s.height, s.choices.effects, s.gpu,
				    s.gpu_finishes);
		effects = s.choices.effects;
		capture_width = pick.best.width;
		capture_height = pick.best.height;
		if (pick.best.interval_num)
			snprintf(rate, sizeof(rate), "%u/%u", pick.best.interval_den, pick.best.interval_num);
	}
	bool framed = effects && s.can_frame && (options.kind != USB || s.choices.framing);
	if (effects && !s.can_frame) {
		fprintf(stderr, "mars-camera-stream %s: Auto framing is unavailable (%s)\n", options.camera,
			!s.gpu ? "it crops on the GPU, and VA-API can't draw here" : "no face finder at " CAMERA_FACE_MODEL);
		tell(CAMERA_SAID_FRAMING, CAMERA_FRAMING_UNAVAILABLE);
	}
	double room = framed ? framing_room(capture_width, capture_height, s.width, s.height) : 1;
	struct plan plan = {
		.source = source,
		.effects = effects,
		.gpu = s.gpu,
		.gpu_finishes = s.gpu_finishes,
		.framed = framed,
		.turn_options = turn_options,
		.turn = turn_direction(&s),
		.width = s.width,
		.height = s.height,
		.work_width = framing_even(s.width * room),
		.work_height = framing_even(s.height * room),
		.rate = rate,
		.preview_socket = s.preview_sink,
	};
	if (framed)
		s.framer = framer_new(options.camera, plan.work_width, plan.work_height, framing_zoom_most(room), tell);
	char *description = pipeline_description(&plan);
	g_free(source);
	GError *error = NULL;
	s.pipeline = gst_parse_launch(description, &error);
	if (error) {
		fprintf(stderr, "mars-camera-stream: %s\n", error->message);
		remove_sink_folder(sink_folder);
		return 1;
	}
	fprintf(stderr, "mars-camera-stream %s: %s\n", options.camera, description);
	g_free(description);
	s.hal = named(s.pipeline, "hal");
	s.post = named(s.pipeline, "post");
	s.balance = named(s.pipeline, "balance");
	s.fitted = named(s.pipeline, "fitted");
	s.turn = named(s.pipeline, "turn");
	s.feed = named(s.pipeline, "feed");
	s.plain_gate = named(s.pipeline, "plain_gate");
	s.look_gate = named(s.pipeline, "look_gate");
	if (s.balance)
		fprintf(stderr, "mars-camera-stream %s: this graphics chip can't adjust or write the picture; the processor does, "
				"without skin tone and sharpness\n", options.camera);
	name_libcamera_sensor(&s, options.camera);
	set_preview_perms(&s);
	if (s.framer)
		framer_attach(s.framer, s.pipeline);
	apply_choices(&s);
	watch_output(&s);
	watch_clean_frames(&s);
	watch_preview_clients(&s);
	fence_branch(&s, &s.preview, "plain_branch", break_preview);
	fence_branch(&s, &s.preview, "look_branch", break_preview);
	if (s.framer)
		fence_branch(&s, &s.sight, "sight_gate", break_sight);

	s.loop = g_main_loop_new(NULL, FALSE);
	GstBus *bus = gst_element_get_bus(s.pipeline);
	gst_bus_add_watch(bus, on_bus, &s);
	gst_object_unref(bus);
	g_unix_signal_add(SIGTERM, on_terminate, &s);
	g_unix_signal_add(SIGINT, on_terminate, &s);
	g_unix_fd_add(CAMERA_GATE_FD, G_IO_IN | G_IO_HUP | G_IO_ERR, on_gate, &s);
	if (options.kind == LINK) {
		fcntl(CAMERA_FEED_FD, F_SETFL, O_NONBLOCK);
		g_unix_fd_add(CAMERA_FEED_FD, G_IO_IN | G_IO_HUP | G_IO_ERR, on_feed, &s);
	}
	g_timeout_add(STALL_TICK_MS, on_hold_tick, &s);

	GFile *dir = g_file_get_parent(s.config_file);
	GFileMonitor *watch = dir ? g_file_monitor_directory(dir, G_FILE_MONITOR_WATCH_MOVES, NULL, NULL) : NULL;
	if (watch)
		g_signal_connect(watch, "changed", G_CALLBACK(on_config_changed), &s);

	if (gst_element_set_state(s.pipeline, GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE) {
		fprintf(stderr, "mars-camera-stream: the pipeline didn't start\n");
		gst_element_set_state(s.pipeline, GST_STATE_NULL);
		remove_sink_folder(sink_folder);
		return 1;
	}
	struct stat made = { 0 };
	if (options.preview) {
		share_preview_memory(options.preview);
		if (listen_for_viewers(&s, options.preview) && stat(options.preview, &made) == 0)
			tell(CAMERA_SAID_PREVIEW, NULL);
	}
	g_main_loop_run(s.loop);
	gst_element_set_state(s.pipeline, GST_STATE_NULL);
	framer_free(s.framer);
	denoiser_free(s.denoiser);
	if (options.preview && still_ours(options.preview, &made))
		unlink(options.preview);
	remove_sink_folder(sink_folder);
	return s.exit_code;
}
