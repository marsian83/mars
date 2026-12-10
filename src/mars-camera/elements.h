#ifndef MARS_CAMERA_ELEMENTS_H
#define MARS_CAMERA_ELEMENTS_H

#include <gst/gst.h>

static inline GstElement *named(GstElement *pipeline, const char *name)
{
	return gst_bin_get_by_name(GST_BIN(pipeline), name);
}

#endif
