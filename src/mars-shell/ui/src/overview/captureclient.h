#pragma once

#include <QHash>
#include <QList>
#include <QObject>
#include <QSocketNotifier>
#include <QString>
#include <QStringList>
#include <QTimer>
#include <chrono>
#include <memory>
#include <optional>
#include <sys/types.h>
#include <vector>

#include "capturesession.h"
#include "dmabufplanes.h"

struct ext_foreign_toplevel_handle_v1;
struct ext_foreign_toplevel_image_capture_source_manager_v1;
struct ext_foreign_toplevel_list_v1;
struct ext_image_copy_capture_manager_v1;
struct ext_output_image_capture_source_manager_v1;
struct gbm_device;
struct wl_display;
struct wl_output;
struct wl_registry;
struct zwp_linux_dmabuf_v1;

struct CaptureRequest {
    QString identifier;
    std::chrono::milliseconds interval;
};

class CaptureClient : public QObject
{
    Q_OBJECT
public:
    explicit CaptureClient(QObject *parent = nullptr);
    ~CaptureClient() override;

    void start(const QString &screen, const QList<CaptureRequest> &windows);
    void add(const QList<CaptureRequest> &windows);
    void release(const QString &key, quint32 id);
    void drop(const QStringList &keys);

    gbm_device *gbm() const { return m_gbm; }
    zwp_linux_dmabuf_v1 *dmabuf() const { return m_dmabuf; }
    ext_image_copy_capture_manager_v1 *captures() const { return m_captures; }
    void openRenderNode(dev_t device);
    static quint32 nextBufferId();
    void reschedule();
    void bufferMade(const QString &key, quint32 id, const SharedPlanes &planes);
    void bufferDropped(const QString &key, quint32 id);
    void frameFilled(const QString &key, quint32 id);
    void windowGone(const QString &key);

    void global(wl_registry *registry, quint32 name, const char *interface, quint32 version);
    void outputNamed(wl_output *output, const char *name);
    void toplevelNamed(ext_foreign_toplevel_handle_v1 *handle, const char *identifier);

    static QString screenKey() { return QStringLiteral("screen"); }

Q_SIGNALS:
    void bufferAdded(const QString &key, quint32 id, const SharedPlanes &planes);
    void bufferRemoved(const QString &key, quint32 id);
    void frameReady(const QString &key, quint32 id);
    void sourceGone(const QString &key);
    void dropped(const QStringList &keys);

private:
    bool connectToCompositor();
    void readEvents();
    void captureDue();
    void flush();
    CaptureSession *session(const QString &key) const;
    void addWindow(const CaptureRequest &request);

    wl_display *m_display = nullptr;
    wl_registry *m_registry = nullptr;
    ext_foreign_toplevel_list_v1 *m_toplevels = nullptr;
    ext_foreign_toplevel_image_capture_source_manager_v1 *m_windowSources = nullptr;
    ext_output_image_capture_source_manager_v1 *m_outputSources = nullptr;
    ext_image_copy_capture_manager_v1 *m_captures = nullptr;
    zwp_linux_dmabuf_v1 *m_dmabuf = nullptr;
    gbm_device *m_gbm = nullptr;
    int m_renderNode = -1;
    QHash<QString, ext_foreign_toplevel_handle_v1 *> m_handles;
    QHash<QString, wl_output *> m_outputs;
    std::vector<wl_output *> m_boundOutputs;
    std::vector<std::unique_ptr<CaptureSession>> m_sessions;
    std::unique_ptr<QSocketNotifier> m_notifier;
    QTimer m_due;
};
