#include "livecapture.h"

#include <QCoreApplication>
#include <QQuickWindow>
#include <QRunnable>
#include <QThread>
#include <chrono>
#include <cmath>

#include "captureclient.h"
#include "dmabuftextures.h"

namespace {

constexpr double kAskBeforeTick = 0.4;
constexpr int kMillisecondsPerSecond = 1000;

std::chrono::milliseconds askEvery(int fps, int tickRate)
{
    const int ticks = std::max(1, int(std::lround(double(tickRate) / fps)));
    return std::chrono::milliseconds(
        int((ticks - kAskBeforeTick) * kMillisecondsPerSecond / tickRate));
}

}

LiveCapture::LiveCapture(QObject *parent) : QObject(parent), m_ticker(this)
{
    qRegisterMetaType<SharedPlanes>("SharedPlanes");
    m_ticker.setTimerType(Qt::PreciseTimer);
    connect(&m_ticker, &QTimer::timeout, this, &LiveCapture::tick);
}

LiveCapture::~LiveCapture() { stop(); }

void LiveCapture::setTickRate(int fps)
{
    if (fps == m_tickRate)
        return;
    m_tickRate = fps;
    if (m_tickRate > 0)
        m_ticker.setInterval(int(std::lround(double(kMillisecondsPerSecond) / m_tickRate)));
    if (running() && m_tickRate > 0)
        m_ticker.start();
    Q_EMIT tickRateChanged();
}

void LiveCapture::start(const QString &screen)
{
    stop();
    disconnect(m_windowGone);
    m_window = nullptr;
    m_textures = std::make_shared<DmabufTextures>();
    auto *thread = new QThread(QCoreApplication::instance());
    auto *client = new CaptureClient;
    m_client = client;
    client->moveToThread(thread);
    connect(client, &CaptureClient::bufferAdded, this, &LiveCapture::bufferAdded);
    connect(client, &CaptureClient::bufferRemoved, this, &LiveCapture::bufferRemoved);
    connect(client, &CaptureClient::frameReady, this, &LiveCapture::frameReady);
    connect(client, &CaptureClient::sourceGone, this, &LiveCapture::sourceGone);
    connect(client, &CaptureClient::dropped, this, &LiveCapture::windowsDropped);
    connect(client, &QObject::destroyed, thread, &QThread::quit);
    connect(thread, &QThread::finished, thread, &QObject::deleteLater);
    thread->start();
    QMetaObject::invokeMethod(client, [client, screen] { client->start(screen, {}); });
    if (m_tickRate > 0)
        m_ticker.start();
    Q_EMIT runningChanged();
}

void LiveCapture::watch(const QStringList &identifiers, int fps)
{
    if (!m_client || identifiers.isEmpty() || fps <= 0 || m_tickRate <= 0)
        return;
    QList<CaptureRequest> requests;
    for (const QString &identifier : identifiers)
        requests.append({identifier, askEvery(fps, m_tickRate)});
    CaptureClient *client = m_client;
    QMetaObject::invokeMethod(client, [client, requests] { client->add(requests); });
}

void LiveCapture::unwatch(const QStringList &identifiers)
{
    if (!m_client || identifiers.isEmpty())
        return;
    CaptureClient *client = m_client;
    QMetaObject::invokeMethod(client, [client, identifiers] { client->drop(identifiers); });
}

void LiveCapture::stop()
{
    if (!m_client)
        return;
    disconnect(m_client, nullptr, this, nullptr);
    QMetaObject::invokeMethod(m_client, &QObject::deleteLater);
    m_client = nullptr;
    m_ticker.stop();
    if (m_window)
        m_window->scheduleRenderJob(QRunnable::create([textures = m_textures] { textures->clear(); }),
                                    QQuickWindow::NoStage);
    m_textures.reset();
    m_streams.clear();
    m_users.clear();
    m_doomed.clear();
    m_framed.clear();
    m_gone.clear();
    Q_EMIT framedChanged();
    Q_EMIT goneChanged();
    Q_EMIT runningChanged();
}

void LiveCapture::bufferAdded(const QString &key, quint32 id, const SharedPlanes &planes)
{
    m_streams[key].buffers.insert(id, planes);
}

void LiveCapture::bufferRemoved(const QString &key, quint32 id)
{
    m_streams[key].buffers.remove(id);
    m_doomed.insert(id);
}

void LiveCapture::frameReady(const QString &key, quint32 id)
{
    Stream &stream = m_streams[key];
    if (key == CaptureClient::screenKey()) {
        show(key, stream, id);
        Q_EMIT screenReady();
        return;
    }
    const std::optional<quint32> unshown = stream.held;
    stream.held = id;
    if (unshown)
        giveBack(key, *unshown);
}

void LiveCapture::sourceGone(const QString &key)
{
    if (!m_gone.contains(key)) {
        m_gone.append(key);
        Q_EMIT goneChanged();
    }
    if (key == CaptureClient::screenKey())
        Q_EMIT screenReady();
}

void LiveCapture::windowsDropped(const QStringList &keys)
{
    for (const QString &key : keys)
        m_streams.remove(key);
    const auto dropped = [&keys](const QString &key) { return keys.contains(key); };
    if (m_framed.removeIf(dropped) > 0)
        Q_EMIT framedChanged();
    if (m_gone.removeIf(dropped) > 0)
        Q_EMIT goneChanged();
}

void LiveCapture::tick()
{
    for (auto it = m_streams.begin(); it != m_streams.end(); ++it)
        if (it->held)
            show(it.key(), *it, *it->held);
    ++m_beat;
    Q_EMIT beaten();
}

void LiveCapture::show(const QString &key, Stream &stream, quint32 id)
{
    const std::optional<quint32> before = stream.shown;
    stream.shown = id;
    if (stream.held == id)
        stream.held.reset();
    if (!m_framed.contains(key)) {
        m_framed.append(key);
        Q_EMIT framedChanged();
    }
    Q_EMIT pictureChanged(key);
    if (before && *before != id)
        giveBack(key, *before);
}

void LiveCapture::giveBack(const QString &key, quint32 id)
{
    const auto stream = m_streams.constFind(key);
    if (!m_client || stream == m_streams.cend() || m_users.value(id) > 0 || stream->shown == id
        || stream->held == id)
        return;
    CaptureClient *client = m_client;
    QMetaObject::invokeMethod(client, [client, key, id] { client->release(key, id); });
}

void LiveCapture::use(quint32 id) { ++m_users[id]; }

void LiveCapture::unuse(const QString &key, quint32 id)
{
    if (--m_users[id] > 0)
        return;
    m_users.remove(id);
    giveBack(key, id);
}

std::optional<quint32> LiveCapture::shownBuffer(const QString &key) const
{
    const auto stream = m_streams.constFind(key);
    return stream == m_streams.cend() ? std::nullopt : stream->shown;
}

void LiveCapture::watchWindow(QQuickWindow *window)
{
    if (m_window == window)
        return;
    disconnect(m_windowGone);
    m_window = window;
    std::weak_ptr<DmabufTextures> textures = m_textures;
    m_windowGone = connect(
        window, &QQuickWindow::sceneGraphInvalidated, this,
        [textures] {
            if (const auto alive = textures.lock())
                alive->clear();
        },
        Qt::DirectConnection);
}

QSGTexture *LiveCapture::texture(const QString &key, QQuickWindow *window)
{
    if (!m_textures)
        return nullptr;
    watchWindow(window);
    for (const quint32 id : std::as_const(m_doomed))
        if (m_users.value(id) == 0)
            m_textures->forget(id);
    m_doomed.removeIf([this](quint32 id) { return m_users.value(id) == 0; });
    const auto stream = m_streams.constFind(key);
    if (stream == m_streams.cend() || !stream->shown)
        return nullptr;
    const SharedPlanes planes = stream->buffers.value(*stream->shown);
    return planes ? m_textures->forBuffer(*stream->shown, *planes, window) : nullptr;
}
