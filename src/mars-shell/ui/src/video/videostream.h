#pragma once

#include <QLatin1StringView>
#include <QObject>
#include <QSize>
#include <QString>

#if !defined(Q_OS_WASM)
#include <QFileSystemWatcher>
#include <QMutex>
#include <QTimer>
#include <atomic>

#include <gst/app/gstappsink.h>
#include <gst/gst.h>

#include "camerawant.h"
#endif

class VideoStream : public QObject
{
    Q_OBJECT
public:
    enum class Direction { Upright, TurnedLeft, UpsideDown, TurnedRight, Mirrored };
    static constexpr QLatin1StringView kCameraSource{"camera:"};

#if defined(Q_OS_WASM)
    explicit VideoStream(QObject *parent = nullptr) : QObject(parent) {}
    void play(const QString &) {}
    void stop() {}
    void setPaused(bool) {}
    void setDirection(Direction) {}
    void setReadsCodes(bool) {}
#else
    explicit VideoStream(QObject *parent = nullptr);
    ~VideoStream() override;

    void play(const QString &source);
    void stop();
    void setPaused(bool paused);
    void setDirection(Direction direction);
    void setReadsCodes(bool readsCodes);
    GstSample *takeNewest();
    quint64 generation() const { return m_generation; }
#endif

Q_SIGNALS:
    void frameArrived(QSize size);
    void codeSeen(const QString &text);
    void codeGone();

#if !defined(Q_OS_WASM)
private:
    void open();
    bool openPipe();
    bool previewThere();
    QByteArray sourceElements(bool file) const;
    void close();
    void waitForPipe();
    void previewOffered(const QString &path);
    void previewWithdrawn();
    void failed(quint64 generation, const QString &why);
    void playAgain(quint64 generation);
    void keep(GstSample *sample);
    void sawFrame(quint64 generation, QSize size);
    void sawCode(quint64 generation, const QString &text);
    QByteArray pipelineFrom(const QByteArray &source, bool paced) const;
    static QString codeIn(GstMessage *message);
    static GstFlowReturn sampleReady(GstAppSink *sink, gpointer self);
    static GstFlowReturn prerollReady(GstAppSink *sink, gpointer self);
    static gboolean allocationAsked(GstAppSink *sink, GstQuery *query, gpointer self);
    static GstBusSyncReply busMessage(GstBus *bus, GstMessage *message, gpointer self);

    QString m_source;
    QString m_path;
    bool m_camera = false;
    CameraWant m_want;
    Direction m_direction = Direction::Upright;
    GstElement *m_pipeline = nullptr;
    int m_fd = -1;
    bool m_paused = false;
    bool m_readsCodes = false;
    QTimer m_codeInView;
    std::atomic<quint64> m_generation = 0;
    QFileSystemWatcher m_pipeWatch;
    QTimer m_retry;
    QMutex m_newestLock;
    GstSample *m_newest = nullptr;
    bool m_told = false;
#endif
};
