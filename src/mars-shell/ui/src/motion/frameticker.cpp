#include "spring.h"

#include <QQuickItem>
#include <QQuickWindow>

FrameTicker::FrameTicker(QObject *parent) : QObject(parent)
{
    m_wake.setSingleShot(true);
    connect(&m_wake, &QTimer::timeout, this, &FrameTicker::followWindow);
}

FrameTicker::~FrameTicker()
{
    if (m_clock)
        m_clock->remove(this);
}

void FrameTicker::setRunning(bool running)
{
    if (running == m_running)
        return;
    m_running = running;
    Q_EMIT runningChanged();
    if (m_complete)
        followWindow();
}

void FrameTicker::setInterval(int interval)
{
    if (interval == m_interval)
        return;
    m_interval = interval;
    Q_EMIT intervalChanged();
}

void FrameTicker::componentComplete()
{
    m_complete = true;
    for (QObject *ancestor = parent(); ancestor; ancestor = ancestor->parent()) {
        if (auto *item = qobject_cast<QQuickItem *>(ancestor)) {
            connect(item, &QQuickItem::windowChanged, this, &FrameTicker::followWindow);
            break;
        }
    }
    followWindow();
}

void FrameTicker::followWindow()
{
    if (m_clock)
        m_clock->remove(this);
    m_clock = nullptr;
    if (!m_running) {
        m_wake.stop();
        m_lastTickAt = -1;
        return;
    }
    m_clock = FrameClock::of(windowOf(this));
    if (m_clock)
        m_clock->add(this);
}

bool FrameTicker::advance(double dt)
{
    if (m_interval <= 0) {
        Q_EMIT tick(dt);
        return m_running;
    }
    const double now = monotonicNow();
    Q_EMIT tick(m_lastTickAt < 0 ? dt : now - m_lastTickAt);
    m_lastTickAt = now;
    if (m_running)
        m_wake.start(m_interval);
    return false;
}
