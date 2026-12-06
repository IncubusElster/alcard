/* SPDX-License-Identifier: GPL-3.0-or-later */
#include <gst/base/gstbasetransform.h>

#define PACKAGE "alcard-camera"

typedef GstBaseTransform CaptureClock;
typedef GstBaseTransformClass CaptureClockClass;
G_DEFINE_TYPE(CaptureClock, capture_clock, GST_TYPE_BASE_TRANSFORM)

static GstStaticPadTemplate sink = GST_STATIC_PAD_TEMPLATE(
    "sink", GST_PAD_SINK, GST_PAD_ALWAYS, GST_STATIC_CAPS_ANY);
static GstStaticPadTemplate src = GST_STATIC_PAD_TEMPLATE(
    "src", GST_PAD_SRC, GST_PAD_ALWAYS, GST_STATIC_CAPS_ANY);

static GstFlowReturn stamp_frame(GstBaseTransform *self, GstBuffer *buffer)
{
    /* Some first IMX219 timestamps wrap below the pipeline base time. Give
     * each incoming camera buffer the same running clock used by audio. Do
     * this before the encoder and any queues, preserving real frame gaps. */
    GstClockTime now = gst_element_get_current_running_time(GST_ELEMENT(self));
    if (!GST_CLOCK_TIME_IS_VALID(now))
        return GST_BASE_TRANSFORM_FLOW_DROPPED;
    GST_BUFFER_PTS(buffer) = now;
    GST_BUFFER_DTS(buffer) = GST_CLOCK_TIME_NONE;
    return GST_FLOW_OK;
}

static void capture_clock_class_init(CaptureClockClass *klass)
{
    GstElementClass *element = GST_ELEMENT_CLASS(klass);
    gst_element_class_set_static_metadata(element, "Alcard capture clock",
        "Filter/Video", "Timestamp incoming camera frames on the pipeline clock", "Alcard");
    gst_element_class_add_static_pad_template(element, &sink);
    gst_element_class_add_static_pad_template(element, &src);
    klass->transform_ip = stamp_frame;
}

static void capture_clock_init(CaptureClock *self)
{
    gst_base_transform_set_in_place(self, TRUE);
}

static gboolean register_clock(GstPlugin *plugin)
{
    return gst_element_register(plugin, "alcardcaptureclock", GST_RANK_NONE,
        capture_clock_get_type());
}

GST_PLUGIN_DEFINE(GST_VERSION_MAJOR, GST_VERSION_MINOR, alcardcamera,
    "Alcard camera timestamp filter", register_clock, "0.1.0", "GPL", PACKAGE,
    "https://github.com/IncubusElster/alcard")
