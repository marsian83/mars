#include "livecapture.h"

#include <QQuickItem>
#include <QQuickWindow>
#include <QSGTexture>
#include <QTimer>
#include <QtMath>
#include <memory>
#include <private/qquickshadereffectsource_p.h>

#include "webdesktop.h"

LiveCapture::LiveCapture(QObject *parent) : QObject(parent) {}

LiveCapture::~LiveCapture()
{
    stop();
}

void LiveCapture::setTickRate(int fps)
{
    if (fps == m_tickRate)
        return;
    m_tickRate = fps;
    Q_EMIT tickRateChanged();
}

void LiveCapture::start(const QString &)
{
    stop();
    m_running = true;
    ++m_round;
    Q_EMIT runningChanged();
    capture(QStringLiteral("screen"), WebDesktop::instance()->desk());
}

void LiveCapture::watch(const QStringList &identifiers, int)
{
    WebDesktop *desktop = WebDesktop::instance();
    for (const QString &key : identifiers) {
        if (m_sources.contains(key))
            continue;
        QQuickItem *frame = desktop->frameOf(key);
        if (!frame || frame->width() <= 0 || frame->height() <= 0)
            continue;
        showSpace(frame->parentItem());
        capture(key, frame);
    }
}

void LiveCapture::showSpace(QQuickItem *space)
{
    if (!space || space->isVisible())
        return;
    space->setOpacity(0);
    space->setVisible(true);
    m_shownSpaces.append(space);
}

void LiveCapture::restoreSpaces()
{
    WebDesktop *desktop = WebDesktop::instance();
    for (const QPointer<QQuickItem> &space : std::as_const(m_shownSpaces)) {
        if (!space || space->opacity() != 0)
            continue;
        if (space != desktop->appHost() && space->x() == 0)
            space->setVisible(false);
        space->setOpacity(1);
    }
    m_shownSpaces.clear();
}

void LiveCapture::capture(const QString &key, QQuickItem *item)
{
    QQuickWindow *window = WebDesktop::instance()->window();
    if (!item || !window)
        return;
    const qreal ratio = window->effectiveDevicePixelRatio();
    auto *source = new QQuickShaderEffectSource(window->contentItem());
    source->setSize(QSizeF(1, 1));
    source->setPosition(QPointF(-8, -8));
    source->setSourceItem(item);
    source->setLive(false);
    source->setHideSource(false);
    source->setSmooth(true);
    source->setTextureSize(QSize(qCeil(item->width() * ratio), qCeil(item->height() * ratio)));
    m_sources.insert(key, source);
    const int round = m_round;
    auto done = std::make_shared<QMetaObject::Connection>();
    *done = connect(window, &QQuickWindow::afterRendering, this, [this, done, key, round] {
        disconnect(*done);
        QTimer::singleShot(0, this, [this, key, round] {
            if (m_running && round == m_round)
                arrived(key);
        });
    });
    window->update();
}

void LiveCapture::arrived(const QString &key)
{
    if (!m_framed.contains(key)) {
        m_framed.append(key);
        Q_EMIT framedChanged();
    }
    ++m_beat;
    Q_EMIT beaten();
    Q_EMIT pictureChanged(key);
    if (key == QStringLiteral("screen"))
        Q_EMIT screenReady();
}

void LiveCapture::stop()
{
    const bool was = m_running;
    m_running = false;
    for (const QPointer<QQuickShaderEffectSource> &source : std::as_const(m_sources))
        if (source)
            source->deleteLater();
    m_sources.clear();
    restoreSpaces();
    if (!m_framed.isEmpty()) {
        m_framed.clear();
        Q_EMIT framedChanged();
    }
    if (was)
        Q_EMIT runningChanged();
}

QSGTexture *LiveCapture::texture(const QString &key, QQuickWindow *)
{
    const QPointer<QQuickShaderEffectSource> source = m_sources.value(key);
    if (!source || !source->isTextureProvider())
        return nullptr;
    QSGTextureProvider *provider = source->textureProvider();
    return provider ? provider->texture() : nullptr;
}
