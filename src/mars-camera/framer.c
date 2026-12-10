#include "framer.h"

#include <stdio.h>

#include <gst/app/gstappsink.h>
#include <gst/video/video.h>

#include "camera.h"
#include "elements.h"
#include "faces.h"
#include "framing.h"

#define SIGHT_WIDTH 320
#define SIGHT_WAIT_NS GST_SECOND
#define WHY_SIZE 256

struct framer {
	char *camera;
	int work_width;
	int work_height;
	int sight_width;
	int sight_height;
	framer_said tell;
	GstElement *sight;
	GstElement *sight_gate;
	GMutex lock;
	GCond wake;
	struct framing framing;
	bool on;
	bool stopping;
	gint broken;
	gint64 next_look;
	guint switches;
	GThread *finder;
};

static double seconds_now(void)
{
	return (double)g_get_monotonic_time() / G_USEC_PER_SEC;
}

void framer_sight_size(int work_width, int work_height, int *width, int *height)
{
	*width = SIGHT_WIDTH;
	*height = MAX(2, framing_even((double)SIGHT_WIDTH * work_height / MAX(work_width, 1)));
}

struct framer *framer_new(const char *camera, int work_width, int work_height, double zoom_most, framer_said tell)
{
	struct framer *f = g_new0(struct framer, 1);
	f->camera = g_strdup(camera);
	f->work_width = work_width;
	f->work_height = work_height;
	f->tell = tell;
	framer_sight_size(work_width, work_height, &f->sight_width, &f->sight_height);
	g_mutex_init(&f->lock);
	g_cond_init(&f->wake);
	framing_start(&f->framing, zoom_most);
	return f;
}

static void put_crop(GstBuffer *buffer, struct crop crop, int width, int height)
{
	GstVideoCropMeta *meta = gst_buffer_get_video_crop_meta(buffer);
	if (meta) {
		guint64 shown_width = meta->width, shown_height = meta->height;
		meta->x += (guint)((guint64)crop.left * shown_width / (guint64)width);
		meta->y += (guint)((guint64)crop.top * shown_height / (guint64)height);
		meta->width = (guint)((guint64)crop.width * shown_width / (guint64)width);
		meta->height = (guint)((guint64)crop.height * shown_height / (guint64)height);
		return;
	}
	meta = gst_buffer_add_video_crop_meta(buffer);
	if (meta) {
		meta->x = (guint)crop.left;
		meta->y = (guint)crop.top;
		meta->width = (guint)crop.width;
		meta->height = (guint)crop.height;
	}
}

static GstPadProbeReturn on_framed_frame(GstPad *pad, GstPadProbeInfo *info, gpointer data)
{
	(void)pad;
	struct framer *f = data;
	g_mutex_lock(&f->lock);
	struct view view = framing_view(&f->framing, seconds_now());
	g_mutex_unlock(&f->lock);
	struct crop crop = framing_crop(view, f->work_width, f->work_height);
	if (crop.width == f->work_width && crop.height == f->work_height)
		return GST_PAD_PROBE_OK;
	GstBuffer *buffer = gst_buffer_make_writable(GST_PAD_PROBE_INFO_BUFFER(info));
	GST_PAD_PROBE_INFO_DATA(info) = buffer;
	put_crop(buffer, crop, f->work_width, f->work_height);
	return GST_PAD_PROBE_OK;
}

static GstSample *take_sight(struct framer *f)
{
	GstAppSink *sink = GST_APP_SINK(f->sight);
	GstSample *stale = gst_app_sink_try_pull_sample(sink, 0);
	if (stale)
		gst_sample_unref(stale);
	g_object_set(f->sight_gate, "drop", FALSE, NULL);
	GstSample *sample = gst_app_sink_try_pull_sample(sink, SIGHT_WAIT_NS);
	g_object_set(f->sight_gate, "drop", TRUE, NULL);
	return sample;
}

static int look(struct faces *finder, GstSample *sample, struct face *found, char *why, size_t why_size)
{
	GstCaps *caps = gst_sample_get_caps(sample);
	GstBuffer *buffer = gst_sample_get_buffer(sample);
	GstVideoInfo info;
	if (!caps || !buffer || !gst_video_info_from_caps(&info, caps) || GST_VIDEO_INFO_FORMAT(&info) != GST_VIDEO_FORMAT_NV12) {
		snprintf(why, why_size, "the thumbnail isn't NV12");
		return -1;
	}
	GstVideoFrame frame;
	if (!gst_video_frame_map(&frame, &info, buffer, GST_MAP_READ)) {
		snprintf(why, why_size, "the thumbnail can't be read");
		return -1;
	}
	struct nv12 picture = {
		.y = GST_VIDEO_FRAME_PLANE_DATA(&frame, 0),
		.uv = GST_VIDEO_FRAME_PLANE_DATA(&frame, 1),
		.width = GST_VIDEO_FRAME_WIDTH(&frame),
		.height = GST_VIDEO_FRAME_HEIGHT(&frame),
		.stride_y = GST_VIDEO_FRAME_PLANE_STRIDE(&frame, 0),
		.stride_uv = GST_VIDEO_FRAME_PLANE_STRIDE(&frame, 1),
	};
	int count = faces_find(finder, &picture, found, FACES_MOST, why, why_size);
	gst_video_frame_unmap(&frame);
	return count;
}

static void look_once(struct framer *f, struct faces *finder)
{
	guint switches = f->switches;
	g_mutex_unlock(&f->lock);
	GstSample *sample = take_sight(f);
	struct face found[FACES_MOST];
	char why[WHY_SIZE] = "the face finder failed";
	int count = sample ? look(finder, sample, found, why, sizeof(why)) : -1;
	if (sample)
		gst_sample_unref(sample);
	if (sample && count < 0)
		framer_broken(f, why);
	g_mutex_lock(&f->lock);
	if (switches != f->switches)
		return;
	double now = seconds_now();
	if (count >= 0)
		framing_saw(&f->framing, now, found, count);
	f->next_look = g_get_monotonic_time() + (gint64)(framing_next_look(&f->framing, now) * G_USEC_PER_SEC);
}

static struct faces *open_finder(struct framer *f)
{
	char why[WHY_SIZE] = "out of memory";
	struct faces *finder = faces_open(CAMERA_FACE_MODEL, f->sight_width, f->sight_height, why, sizeof(why));
	if (finder)
		f->tell(CAMERA_SAID_FRAMING, CAMERA_FRAMING_READY);
	else
		framer_broken(f, why);
	return finder;
}

static gpointer find_faces(gpointer data)
{
	struct framer *f = data;
	struct faces *finder = NULL;
	g_mutex_lock(&f->lock);
	while (!f->stopping) {
		bool idle = !f->on || g_atomic_int_get(&f->broken);
		if (idle && finder) {
			g_mutex_unlock(&f->lock);
			faces_close(finder);
			finder = NULL;
			g_mutex_lock(&f->lock);
		} else if (idle) {
			g_cond_wait(&f->wake, &f->lock);
		} else if (!finder) {
			g_mutex_unlock(&f->lock);
			finder = open_finder(f);
			g_mutex_lock(&f->lock);
		} else if (g_get_monotonic_time() < f->next_look) {
			g_cond_wait_until(&f->wake, &f->lock, f->next_look);
		} else {
			look_once(f, finder);
		}
	}
	g_mutex_unlock(&f->lock);
	faces_close(finder);
	return NULL;
}

static void watch_framed_frames(struct framer *f, GstElement *pipeline)
{
	GstElement *post = named(pipeline, "post");
	if (!post)
		return;
	GstPad *pad = gst_element_get_static_pad(post, "sink");
	gst_pad_add_probe(pad, GST_PAD_PROBE_TYPE_BUFFER, on_framed_frame, f, NULL);
	gst_object_unref(pad);
	gst_object_unref(post);
}

void framer_attach(struct framer *f, GstElement *pipeline)
{
	f->sight = named(pipeline, "sight");
	f->sight_gate = named(pipeline, "sight_gate");
	if (!f->sight || !f->sight_gate) {
		framer_broken(f, "the pipeline has no thumbnail branch");
		return;
	}
	watch_framed_frames(f, pipeline);
}

void framer_switch(struct framer *f, bool on)
{
	g_mutex_lock(&f->lock);
	f->on = on;
	f->next_look = 0;
	f->switches++;
	framing_switch(&f->framing, seconds_now(), on && !g_atomic_int_get(&f->broken));
	g_cond_broadcast(&f->wake);
	g_mutex_unlock(&f->lock);
	if (on && !f->finder && !g_atomic_int_get(&f->broken))
		f->finder = g_thread_new("mars-framing", find_faces, f);
}

void framer_broken(struct framer *f, const char *why)
{
	if (!g_atomic_int_compare_and_exchange(&f->broken, 0, 1))
		return;
	fprintf(stderr, "mars-camera-stream %s: Auto framing is unavailable (%s); the camera goes on without it\n", f->camera,
		why);
	f->tell(CAMERA_SAID_FRAMING, CAMERA_FRAMING_UNAVAILABLE);
	g_mutex_lock(&f->lock);
	framing_switch(&f->framing, seconds_now(), false);
	g_cond_broadcast(&f->wake);
	g_mutex_unlock(&f->lock);
}

void framer_free(struct framer *f)
{
	if (!f)
		return;
	g_mutex_lock(&f->lock);
	f->stopping = true;
	g_cond_broadcast(&f->wake);
	g_mutex_unlock(&f->lock);
	if (f->finder)
		g_thread_join(f->finder);
	if (f->sight)
		gst_object_unref(f->sight);
	if (f->sight_gate)
		gst_object_unref(f->sight_gate);
	g_mutex_clear(&f->lock);
	g_cond_clear(&f->wake);
	g_free(f->camera);
	g_free(f);
}
