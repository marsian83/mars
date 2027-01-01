#include "capturesession.h"

#include <algorithm>
#include <cstdio>
#include <drm_fourcc.h>
#include <gbm.h>
#include <wayland-client.h>

#include "captureclient.h"
#include "wayland-ext-image-capture-source-v1-client-protocol.h"
#include "wayland-ext-image-copy-capture-v1-client-protocol.h"
#include "wayland-linux-dmabuf-v1-client-protocol.h"

namespace {

CaptureSession *sessionOf(void *data)
{
    return static_cast<CaptureSession *>(data);
}

void onBufferSize(void *data, ext_image_copy_capture_session_v1 *, uint32_t width, uint32_t height)
{
    sessionOf(data)->bufferSize(width, height);
}

void onShmFormat(void *, ext_image_copy_capture_session_v1 *, uint32_t) {}

void onDmabufDevice(void *data, ext_image_copy_capture_session_v1 *, wl_array *device)
{
    if (device->size == sizeof(dev_t))
        sessionOf(data)->dmabufDevice(*static_cast<dev_t *>(device->data));
}

void onDmabufFormat(void *data, ext_image_copy_capture_session_v1 *, uint32_t format,
                    wl_array *modifiers)
{
    sessionOf(data)->dmabufFormat(format, static_cast<const uint64_t *>(modifiers->data),
                                  modifiers->size / sizeof(uint64_t));
}

void onDone(void *data, ext_image_copy_capture_session_v1 *)
{
    sessionOf(data)->constraintsDone();
}

void onStopped(void *data, ext_image_copy_capture_session_v1 *)
{
    sessionOf(data)->stopped();
}

const ext_image_copy_capture_session_v1_listener kSessionListener = {
    .buffer_size = onBufferSize,
    .shm_format = onShmFormat,
    .dmabuf_device = onDmabufDevice,
    .dmabuf_format = onDmabufFormat,
    .done = onDone,
    .stopped = onStopped,
};

void onTransform(void *, ext_image_copy_capture_frame_v1 *, uint32_t) {}
void onDamage(void *, ext_image_copy_capture_frame_v1 *, int32_t, int32_t, int32_t, int32_t) {}
void onPresentationTime(void *, ext_image_copy_capture_frame_v1 *, uint32_t, uint32_t, uint32_t) {}
void onReady(void *data, ext_image_copy_capture_frame_v1 *)
{
    sessionOf(data)->frameReady();
}

void onFailed(void *data, ext_image_copy_capture_frame_v1 *, uint32_t reason)
{
    if (reason == EXT_IMAGE_COPY_CAPTURE_FRAME_V1_FAILURE_REASON_STOPPED)
        sessionOf(data)->stopped();
    else
        sessionOf(data)->frameFailed(
            reason == EXT_IMAGE_COPY_CAPTURE_FRAME_V1_FAILURE_REASON_BUFFER_CONSTRAINTS);
}

const ext_image_copy_capture_frame_v1_listener kFrameListener = {
    .transform = onTransform,
    .damage = onDamage,
    .presentation_time = onPresentationTime,
    .ready = onReady,
    .failed = onFailed,
};

bool betterFormat(quint32 offered, quint32 chosen)
{
    return offered == DRM_FORMAT_ARGB8888 ||
           (offered == DRM_FORMAT_XRGB8888 && chosen != DRM_FORMAT_ARGB8888);
}

}

CaptureSession::CaptureSession(CaptureClient &client, const QString &key,
                               ext_image_capture_source_v1 *source,
                               std::optional<std::chrono::milliseconds> interval)
    : m_client(client)
    , m_key(key)
    , m_source(source)
    , m_interval(interval)
{
    m_session = ext_image_copy_capture_manager_v1_create_session(client.captures(), source, 0);
    ext_image_copy_capture_session_v1_add_listener(m_session, &kSessionListener, this);
}

CaptureSession::~CaptureSession()
{
    cancelFrame();
    for (Buffer &buffer : m_buffers)
        destroy(buffer);
    for (Buffer &buffer : m_retired)
        destroy(buffer);
    if (m_session)
        ext_image_copy_capture_session_v1_destroy(m_session);
    ext_image_capture_source_v1_destroy(m_source);
}

bool CaptureSession::isFree(const Buffer &buffer)
{
    return buffer.id && !buffer.lent;
}

std::optional<CaptureSession::Clock::time_point> CaptureSession::dueAt() const
{
    if (m_gone || m_frame || !m_ready || (!m_interval && m_shotTaken) ||
        std::ranges::none_of(m_buffers, isFree))
        return std::nullopt;
    if (!m_lastReady || !m_interval)
        return Clock::time_point{};
    return *m_lastReady + *m_interval;
}

void CaptureSession::captureIfDue()
{
    const auto due = dueAt();
    if (!due || Clock::now() < *due)
        return;
    m_capturing = &*std::ranges::find_if(m_buffers, isFree);
    m_frame = ext_image_copy_capture_session_v1_create_frame(m_session);
    ext_image_copy_capture_frame_v1_add_listener(m_frame, &kFrameListener, this);
    ext_image_copy_capture_frame_v1_attach_buffer(m_frame, m_capturing->wl);
    ext_image_copy_capture_frame_v1_damage_buffer(m_frame, 0, 0, int(m_width), int(m_height));
    ext_image_copy_capture_frame_v1_capture(m_frame);
}

void CaptureSession::release(quint32 id)
{
    for (Buffer &buffer : m_buffers)
        if (buffer.id == id) {
            buffer.lent = false;
            m_client.reschedule();
            return;
        }
    for (auto it = m_retired.begin(); it != m_retired.end(); ++it)
        if (it->id == id) {
            destroy(*it);
            m_retired.erase(it);
            return;
        }
}

void CaptureSession::dmabufDevice(dev_t device)
{
    m_client.openRenderNode(device);
}

void CaptureSession::startNewConstraints()
{
    if (!m_newBatch)
        return;
    m_newBatch = false;
    m_fourcc = 0;
    m_modifiers.clear();
}

void CaptureSession::bufferSize(quint32 width, quint32 height)
{
    startNewConstraints();
    m_width = width;
    m_height = height;
}

void CaptureSession::dmabufFormat(quint32 fourcc, const uint64_t *modifiers, size_t count)
{
    startNewConstraints();
    if (!betterFormat(fourcc, m_fourcc))
        return;
    m_fourcc = fourcc;
    m_modifiers.assign(modifiers, modifiers + count);
}

void CaptureSession::constraintsDone()
{
    m_newBatch = true;
    m_ready = false;
    cancelFrame();
    retireBuffers();
    if (!m_client.gbm() || !m_fourcc || m_modifiers.empty() || !m_width) {
        giveUp("no usable dmabuf format");
        return;
    }
    for (Buffer &buffer : m_buffers)
        if (!allocate(buffer)) {
            giveUp("buffer allocation failed");
            return;
        }
    m_ready = true;
    m_client.reschedule();
}

void CaptureSession::retireBuffers()
{
    for (Buffer &buffer : m_buffers) {
        if (buffer.lent)
            m_retired.push_back(buffer);
        else
            destroy(buffer);
        buffer = Buffer{};
    }
}

void CaptureSession::stopped()
{
    cancelFrame();
    if (m_gone)
        return;
    m_gone = true;
    m_client.windowGone(m_key);
}

void CaptureSession::giveUp(const char *why)
{
    std::fprintf(stderr, "mars-ui: capture %s: %s\n", qPrintable(m_key), why);
    stopped();
}

void CaptureSession::frameReady()
{
    ext_image_copy_capture_frame_v1_destroy(m_frame);
    m_frame = nullptr;
    Buffer *filled = m_capturing;
    m_capturing = nullptr;
    m_lastReady = Clock::now();
    m_shotTaken = true;
    if (filled && filled->id) {
        filled->lent = true;
        m_client.frameFilled(m_key, filled->id);
    }
    m_client.reschedule();
}

void CaptureSession::frameFailed(bool constraintsChanged)
{
    ext_image_copy_capture_frame_v1_destroy(m_frame);
    m_frame = nullptr;
    m_capturing = nullptr;
    if (!constraintsChanged)
        m_client.reschedule();
}

void CaptureSession::cancelFrame()
{
    if (!m_frame)
        return;
    ext_image_copy_capture_frame_v1_destroy(m_frame);
    m_frame = nullptr;
    m_capturing = nullptr;
}

bool CaptureSession::allocate(Buffer &buffer)
{
    const uint64_t linear = DRM_FORMAT_MOD_LINEAR;
    bool linearOffered = false;
    for (const uint64_t modifier : m_modifiers)
        linearOffered |= modifier == linear;
    gbm_bo *bo = linearOffered
                     ? gbm_bo_create_with_modifiers2(m_client.gbm(), m_width, m_height, m_fourcc,
                                                     &linear, 1, GBM_BO_USE_RENDERING)
                     : gbm_bo_create_with_modifiers2(
                           m_client.gbm(), m_width, m_height, m_fourcc, m_modifiers.data(),
                           unsigned(m_modifiers.size()), GBM_BO_USE_RENDERING);
    if (!bo)
        return false;
    auto planes = std::make_shared<DmabufPlanes>();
    planes->count = gbm_bo_get_plane_count(bo);
    if (planes->count < 1 || planes->count > 4) {
        gbm_bo_destroy(bo);
        return false;
    }
    planes->width = m_width;
    planes->height = m_height;
    planes->fourcc = m_fourcc;
    planes->modifier = gbm_bo_get_modifier(bo);
    zwp_linux_buffer_params_v1 *params = zwp_linux_dmabuf_v1_create_params(m_client.dmabuf());
    for (int i = 0; i < planes->count; ++i) {
        planes->fds[size_t(i)] = gbm_bo_get_fd_for_plane(bo, i);
        planes->strides[size_t(i)] = gbm_bo_get_stride_for_plane(bo, i);
        planes->offsets[size_t(i)] = gbm_bo_get_offset(bo, i);
        if (planes->fds[size_t(i)] < 0) {
            zwp_linux_buffer_params_v1_destroy(params);
            gbm_bo_destroy(bo);
            return false;
        }
        zwp_linux_buffer_params_v1_add(params, planes->fds[size_t(i)], uint32_t(i),
                                       planes->offsets[size_t(i)], planes->strides[size_t(i)],
                                       uint32_t(planes->modifier >> 32),
                                       uint32_t(planes->modifier & 0xffffffff));
    }
    buffer.wl =
        zwp_linux_buffer_params_v1_create_immed(params, int(m_width), int(m_height), m_fourcc, 0);
    zwp_linux_buffer_params_v1_destroy(params);
    buffer.bo = bo;
    buffer.id = m_client.nextBufferId();
    buffer.lent = false;
    m_client.bufferMade(m_key, buffer.id, planes);
    return true;
}

void CaptureSession::destroy(Buffer &buffer)
{
    if (!buffer.id)
        return;
    if (buffer.wl)
        wl_buffer_destroy(buffer.wl);
    if (buffer.bo)
        gbm_bo_destroy(buffer.bo);
    m_client.bufferDropped(m_key, buffer.id);
    buffer = Buffer{};
}
