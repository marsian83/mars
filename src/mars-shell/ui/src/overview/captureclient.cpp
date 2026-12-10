#include "captureclient.h"

#include <algorithm>
#include <atomic>
#include <cstdio>
#include <cstring>
#include <fcntl.h>
#include <gbm.h>
#include <unistd.h>
#include <wayland-client.h>
#include <xf86drm.h>

#include "wayland-ext-foreign-toplevel-list-v1-client-protocol.h"
#include "wayland-ext-image-capture-source-v1-client-protocol.h"
#include "wayland-ext-image-copy-capture-v1-client-protocol.h"
#include "wayland-linux-dmabuf-v1-client-protocol.h"

namespace {

constexpr quint32 kDmabufVersion = 3;
constexpr quint32 kOutputNameVersion = 4;

CaptureClient *clientOf(void *data) { return static_cast<CaptureClient *>(data); }

void onGlobal(void *data, wl_registry *registry, uint32_t name, const char *interface,
              uint32_t version)
{
    clientOf(data)->global(registry, name, interface, version);
}

void onGlobalRemove(void *, wl_registry *, uint32_t) {}

const wl_registry_listener kRegistryListener = {onGlobal, onGlobalRemove};

void onOutputGeometry(void *, wl_output *, int32_t, int32_t, int32_t, int32_t, int32_t,
                      const char *, const char *, int32_t)
{
}
void onOutputMode(void *, wl_output *, uint32_t, int32_t, int32_t, int32_t) {}
void onOutputDone(void *, wl_output *) {}
void onOutputScale(void *, wl_output *, int32_t) {}
void onOutputName(void *data, wl_output *output, const char *name)
{
    clientOf(data)->outputNamed(output, name);
}
void onOutputDescription(void *, wl_output *, const char *) {}

const wl_output_listener kOutputListener = {
    .geometry = onOutputGeometry,
    .mode = onOutputMode,
    .done = onOutputDone,
    .scale = onOutputScale,
    .name = onOutputName,
    .description = onOutputDescription,
};

void onToplevelClosed(void *, ext_foreign_toplevel_handle_v1 *) {}
void onToplevelDone(void *, ext_foreign_toplevel_handle_v1 *) {}
void onToplevelTitle(void *, ext_foreign_toplevel_handle_v1 *, const char *) {}
void onToplevelAppId(void *, ext_foreign_toplevel_handle_v1 *, const char *) {}
void onToplevelIdentifier(void *data, ext_foreign_toplevel_handle_v1 *handle,
                          const char *identifier)
{
    clientOf(data)->toplevelNamed(handle, identifier);
}

const ext_foreign_toplevel_handle_v1_listener kToplevelListener = {
    .closed = onToplevelClosed,
    .done = onToplevelDone,
    .title = onToplevelTitle,
    .app_id = onToplevelAppId,
    .identifier = onToplevelIdentifier,
};

void onToplevel(void *data, ext_foreign_toplevel_list_v1 *, ext_foreign_toplevel_handle_v1 *handle)
{
    ext_foreign_toplevel_handle_v1_add_listener(handle, &kToplevelListener, data);
}
void onListFinished(void *, ext_foreign_toplevel_list_v1 *) {}

const ext_foreign_toplevel_list_v1_listener kListListener = {
    .toplevel = onToplevel,
    .finished = onListFinished,
};

}

CaptureClient::CaptureClient(QObject *parent) : QObject(parent), m_due(this)
{
    m_due.setSingleShot(true);
    m_due.setTimerType(Qt::PreciseTimer);
    connect(&m_due, &QTimer::timeout, this, &CaptureClient::captureDue);
}

CaptureClient::~CaptureClient()
{
    m_sessions.clear();
    for (ext_foreign_toplevel_handle_v1 *handle : std::as_const(m_handles))
        ext_foreign_toplevel_handle_v1_destroy(handle);
    for (wl_output *output : m_boundOutputs)
        wl_output_release(output);
    if (m_toplevels)
        ext_foreign_toplevel_list_v1_destroy(m_toplevels);
    if (m_windowSources)
        ext_foreign_toplevel_image_capture_source_manager_v1_destroy(m_windowSources);
    if (m_outputSources)
        ext_output_image_capture_source_manager_v1_destroy(m_outputSources);
    if (m_captures)
        ext_image_copy_capture_manager_v1_destroy(m_captures);
    if (m_dmabuf)
        zwp_linux_dmabuf_v1_destroy(m_dmabuf);
    if (m_registry)
        wl_registry_destroy(m_registry);
    if (m_gbm)
        gbm_device_destroy(m_gbm);
    if (m_renderNode >= 0)
        ::close(m_renderNode);
    m_notifier.reset();
    if (m_display) {
        wl_display_flush(m_display);
        wl_display_disconnect(m_display);
    }
}

void CaptureClient::global(wl_registry *registry, quint32 name, const char *interface,
                           quint32 version)
{
    const auto is = [interface](const wl_interface &wanted) {
        return std::strcmp(interface, wanted.name) == 0;
    };
    if (is(ext_foreign_toplevel_list_v1_interface))
        m_toplevels = static_cast<ext_foreign_toplevel_list_v1 *>(
            wl_registry_bind(registry, name, &ext_foreign_toplevel_list_v1_interface, 1));
    else if (is(ext_foreign_toplevel_image_capture_source_manager_v1_interface))
        m_windowSources = static_cast<ext_foreign_toplevel_image_capture_source_manager_v1 *>(
            wl_registry_bind(registry, name,
                             &ext_foreign_toplevel_image_capture_source_manager_v1_interface, 1));
    else if (is(ext_output_image_capture_source_manager_v1_interface))
        m_outputSources = static_cast<ext_output_image_capture_source_manager_v1 *>(wl_registry_bind(
            registry, name, &ext_output_image_capture_source_manager_v1_interface, 1));
    else if (is(ext_image_copy_capture_manager_v1_interface))
        m_captures = static_cast<ext_image_copy_capture_manager_v1 *>(
            wl_registry_bind(registry, name, &ext_image_copy_capture_manager_v1_interface, 1));
    else if (is(zwp_linux_dmabuf_v1_interface) && version >= kDmabufVersion)
        m_dmabuf = static_cast<zwp_linux_dmabuf_v1 *>(
            wl_registry_bind(registry, name, &zwp_linux_dmabuf_v1_interface, kDmabufVersion));
    else if (is(wl_output_interface) && version >= kOutputNameVersion) {
        auto *output = static_cast<wl_output *>(
            wl_registry_bind(registry, name, &wl_output_interface, kOutputNameVersion));
        wl_output_add_listener(output, &kOutputListener, this);
        m_boundOutputs.push_back(output);
    }
}

void CaptureClient::outputNamed(wl_output *output, const char *name)
{
    m_outputs.insert(QString::fromUtf8(name), output);
}

void CaptureClient::toplevelNamed(ext_foreign_toplevel_handle_v1 *handle, const char *identifier)
{
    m_handles.insert(QString::fromUtf8(identifier), handle);
}

bool CaptureClient::connectToCompositor()
{
    m_display = wl_display_connect(nullptr);
    if (!m_display) {
        std::fprintf(stderr, "mars-ui: capture: no Wayland display\n");
        return false;
    }
    m_registry = wl_display_get_registry(m_display);
    wl_registry_add_listener(m_registry, &kRegistryListener, this);
    wl_display_roundtrip(m_display);
    if (!m_toplevels || !m_windowSources || !m_captures || !m_dmabuf) {
        std::fprintf(stderr, "mars-ui: capture: the compositor lacks a protocol it needs\n");
        return false;
    }
    ext_foreign_toplevel_list_v1_add_listener(m_toplevels, &kListListener, this);
    wl_display_roundtrip(m_display);
    wl_display_roundtrip(m_display);
    ext_foreign_toplevel_list_v1_stop(m_toplevels);
    m_notifier = std::make_unique<QSocketNotifier>(wl_display_get_fd(m_display),
                                                   QSocketNotifier::Read);
    connect(m_notifier.get(), &QSocketNotifier::activated, this, &CaptureClient::readEvents);
    return true;
}

void CaptureClient::start(const QString &screen, const QList<CaptureRequest> &windows)
{
    if (!connectToCompositor()) {
        if (!screen.isEmpty())
            Q_EMIT sourceGone(screenKey());
        for (const CaptureRequest &request : windows)
            Q_EMIT sourceGone(request.identifier);
        return;
    }
    wl_output *output = m_outputs.value(screen);
    if (output && m_outputSources) {
        auto *source = ext_output_image_capture_source_manager_v1_create_source(m_outputSources,
                                                                                output);
        m_sessions.push_back(
            std::make_unique<CaptureSession>(*this, screenKey(), source, std::nullopt));
    } else if (!screen.isEmpty()) {
        Q_EMIT sourceGone(screenKey());
    }
    add(windows);
}

void CaptureClient::add(const QList<CaptureRequest> &windows)
{
    if (!m_display)
        return;
    for (const CaptureRequest &request : windows)
        addWindow(request);
    flush();
}

void CaptureClient::addWindow(const CaptureRequest &request)
{
    if (session(request.identifier))
        return;
    ext_foreign_toplevel_handle_v1 *handle = m_handles.value(request.identifier);
    if (!handle) {
        Q_EMIT sourceGone(request.identifier);
        return;
    }
    auto *source = ext_foreign_toplevel_image_capture_source_manager_v1_create_source(
        m_windowSources, handle);
    m_sessions.push_back(
        std::make_unique<CaptureSession>(*this, request.identifier, source, request.interval));
}

CaptureSession *CaptureClient::session(const QString &key) const
{
    const auto found = std::find_if(m_sessions.begin(), m_sessions.end(),
                                    [&key](const auto &s) { return s->key() == key; });
    return found == m_sessions.end() ? nullptr : found->get();
}

void CaptureClient::drop(const QStringList &keys)
{
    std::erase_if(m_sessions, [&keys](const auto &s) { return keys.contains(s->key()); });
    flush();
    reschedule();
    Q_EMIT dropped(keys);
}

void CaptureClient::release(const QString &key, quint32 id)
{
    if (CaptureSession *s = session(key))
        s->release(id);
    flush();
}

void CaptureClient::openRenderNode(dev_t device)
{
    if (m_gbm)
        return;
    drmDevicePtr found = nullptr;
    if (drmGetDeviceFromDevId(device, 0, &found) != 0)
        return;
    const bool hasRender = found->available_nodes & (1 << DRM_NODE_RENDER);
    const char *node = found->nodes[hasRender ? DRM_NODE_RENDER : DRM_NODE_PRIMARY];
    m_renderNode = ::open(node, O_RDWR | O_CLOEXEC);
    drmFreeDevice(&found);
    if (m_renderNode >= 0)
        m_gbm = gbm_create_device(m_renderNode);
}

quint32 CaptureClient::nextBufferId()
{
    static std::atomic<quint32> next{1};
    return next++;
}

void CaptureClient::reschedule()
{
    std::optional<CaptureSession::Clock::time_point> earliest;
    for (const auto &s : m_sessions)
        if (const auto due = s->dueAt(); due && (!earliest || *due < *earliest))
            earliest = due;
    if (!earliest) {
        m_due.stop();
        return;
    }
    const auto wait = std::chrono::ceil<std::chrono::milliseconds>(
        *earliest - CaptureSession::Clock::now());
    m_due.start(std::max(wait, std::chrono::milliseconds(0)));
}

void CaptureClient::captureDue()
{
    for (const auto &s : m_sessions)
        s->captureIfDue();
    flush();
    reschedule();
}

void CaptureClient::readEvents()
{
    if (wl_display_dispatch(m_display) < 0) {
        m_notifier->setEnabled(false);
        for (const auto &s : m_sessions)
            s->stopped();
        return;
    }
    flush();
}

void CaptureClient::flush()
{
    if (m_display)
        wl_display_flush(m_display);
}

void CaptureClient::bufferMade(const QString &key, quint32 id, const SharedPlanes &planes)
{
    Q_EMIT bufferAdded(key, id, planes);
}

void CaptureClient::bufferDropped(const QString &key, quint32 id) { Q_EMIT bufferRemoved(key, id); }

void CaptureClient::frameFilled(const QString &key, quint32 id) { Q_EMIT frameReady(key, id); }

void CaptureClient::windowGone(const QString &key) { Q_EMIT sourceGone(key); }
