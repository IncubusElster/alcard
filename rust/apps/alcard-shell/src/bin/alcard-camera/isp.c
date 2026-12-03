/* SPDX-License-Identifier: GPL-3.0-or-later */
/* GStreamer owns the ISP buffers. The UI can retain a referenced sample while
 * the camera worker pulls the next pair. Only the shutter maps the large one. */
#include <gst/app/gstappsink.h>
#include <gst/video/video.h>
#include <string.h>

typedef struct {
    GstElement *pipeline;
    GstAppSink *sinks[2];
    GstSample *pending[2];
} CameraStreams;

void alcard_streams_close(CameraStreams *streams)
{
    for (unsigned i = 0; i < 2; ++i)
        gst_clear_sample(&streams->pending[i]);
    if (streams->pipeline)
        gst_element_set_state(streams->pipeline, GST_STATE_NULL);
    for (unsigned i = 0; i < 2; ++i)
        gst_clear_object(&streams->sinks[i]);
    gst_clear_object(&streams->pipeline);
    g_free(streams);
}

static gboolean accept_stride(GstAppSink *sink, GstQuery *query, gpointer data)
{
    (void)sink;
    (void)data;
    gst_query_add_allocation_meta(query, GST_VIDEO_META_API_TYPE, NULL);
    return TRUE;
}

CameraStreams *alcard_streams_open(const char *description)
{
    GError *error = NULL;
    CameraStreams *streams = g_new0(CameraStreams, 1);
    if (!gst_init_check(NULL, NULL, &error))
        goto failed;
    streams->pipeline = gst_parse_launch(description, &error);
    if (error || !GST_IS_BIN(streams->pipeline))
        goto failed;
    const char *names[] = {"photo", "preview"};
    for (unsigned i = 0; i < 2; ++i) {
        streams->sinks[i] = GST_APP_SINK(gst_bin_get_by_name(GST_BIN(streams->pipeline), names[i]));
        if (!streams->sinks[i])
            goto failed;
        /* Without GST_VIDEO_META_API_TYPE libcamerasrc may repack every large
         * frame just to remove its DMA row padding. */
        GstAppSinkCallbacks callbacks = { .propose_allocation = accept_stride };
        gst_app_sink_set_callbacks(streams->sinks[i], &callbacks, NULL, NULL);
    }
    if (gst_element_set_state(streams->pipeline, GST_STATE_PLAYING) != GST_STATE_CHANGE_FAILURE)
        return streams;
failed:
    if (error) {
        g_printerr("Camera ISP: %s\n", error->message);
        g_error_free(error);
    }
    alcard_streams_close(streams);
    return NULL;
}

/* 1 = matched pair, 0 = retry, -1 = pipeline ended. Polls are bounded so
 * closing Settings or switching to video never waits for another exposure. */
int alcard_streams_next(CameraStreams *streams, GstSample **photo, GstSample **preview)
{
    GstBus *bus = gst_element_get_bus(streams->pipeline);
    GstMessage *error = gst_bus_pop_filtered(bus, GST_MESSAGE_ERROR);
    gst_object_unref(bus);
    if (error) {
        GError *cause = NULL;
        gst_message_parse_error(error, &cause, NULL);
        g_printerr("Camera ISP: %s\n", cause->message);
        g_error_free(cause);
        gst_message_unref(error);
        return -1;
    }
    for (unsigned i = 0; i < 2; ++i) {
        if (!streams->pending[i])
            streams->pending[i] = gst_app_sink_try_pull_sample(streams->sinks[i], 40 * GST_MSECOND);
        if (!streams->pending[i])
            return gst_app_sink_is_eos(streams->sinks[i]) ? -1 : 0;
    }
    GstBuffer *a = gst_sample_get_buffer(streams->pending[0]);
    GstBuffer *b = gst_sample_get_buffer(streams->pending[1]);
    /* libcamerasrc stamps both outputs of one completed request with its PTS.
     * Reject unset/startup timestamps and never pair by arrival order alone. */
    if (!GST_BUFFER_PTS_IS_VALID(a) || !GST_BUFFER_PTS_IS_VALID(b) ||
        GST_BUFFER_PTS(a) == 0 || GST_BUFFER_PTS(b) == 0 ||
        GST_BUFFER_PTS(a) != GST_BUFFER_PTS(b)) {
        if (!GST_BUFFER_PTS_IS_VALID(a) || !GST_BUFFER_PTS_IS_VALID(b) ||
            GST_BUFFER_PTS(a) == GST_BUFFER_PTS(b)) {
            gst_clear_sample(&streams->pending[0]);
            gst_clear_sample(&streams->pending[1]);
        } else {
            unsigned older = GST_BUFFER_PTS(a) < GST_BUFFER_PTS(b) ? 0 : 1;
            gst_clear_sample(&streams->pending[older]);
        }
        return 0;
    }
    *photo = g_steal_pointer(&streams->pending[0]);
    *preview = g_steal_pointer(&streams->pending[1]);
    return 1;
}

void alcard_sample_release(GstSample *sample)
{
    gst_sample_unref(sample);
}

int alcard_sample_copy(GstSample *sample, unsigned width, unsigned height,
                       unsigned char *dest, size_t len)
{
    GstVideoInfo info;
    GstVideoFrame frame;
    if (len != (size_t)width * height * 3 / 2 ||
        !gst_video_info_from_caps(&info, gst_sample_get_caps(sample)) ||
        GST_VIDEO_INFO_FORMAT(&info) != GST_VIDEO_FORMAT_I420 ||
        GST_VIDEO_INFO_WIDTH(&info) != (int)width || GST_VIDEO_INFO_HEIGHT(&info) != (int)height ||
        !gst_video_frame_map(&frame, &info, gst_sample_get_buffer(sample), GST_MAP_READ))
        return 0;
    for (unsigned i = 0; i < 3; ++i) {
        const guint8 *row = GST_VIDEO_FRAME_PLANE_DATA(&frame, i);
        int stride = GST_VIDEO_FRAME_PLANE_STRIDE(&frame, i);
        unsigned cols = i == 0 ? width : width / 2;
        unsigned rows = i == 0 ? height : height / 2;
        for (unsigned y = 0; y < rows; ++y) {
            memcpy(dest, row, cols);
            dest += cols;
            row += stride;
        }
    }
    gst_video_frame_unmap(&frame);
    return 1;
}
