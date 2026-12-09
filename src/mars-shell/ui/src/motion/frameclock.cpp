#include "spring.h"

#include <QQuickItem>
#include <QQuickWindow>
#include <algorithm>
#include <ctime>

namespace {

constexpr double kFirstFrameSeconds = 1.0 / 60;
constexpr double kLongestFrameSeconds = 0.05;

}

double monotonicNow()
{
    timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return double(now.tv_sec) + double(now.tv_nsec) * 1e-9;
}

bool presenting(QQuickWindow *window)
{
    return window
           && (window->isVisible() || window->property(FrameClock::kDrawnOffscreen).toBool());
}

QQuickWindow *windowOf(QObject *object)
{
    for (; object; object = object->parent())
        if (auto *item = qobject_cast<QQuickItem *>(object))
            return item->window();
    return nullptr;
}

FrameClock *FrameClock::of(QQuickWindow *window)
{
    if (!window)
        return nullptr;
    if (auto *clock = window->findChild<FrameClock *>(QString(), Qt::FindDirectChildrenOnly))
        return clock;
    return new FrameClock(window);
}

void FrameClock::attach(QQuickWindow *window)
{
    of(window);
}

bool FrameClock::busy(QQuickWindow *window)
{
    auto *clock =
        window ? window->findChild<FrameClock *>(QString(), Qt::FindDirectChildrenOnly) : nullptr;
    return clock && !clock->idle();
}

bool FrameClock::springsMoving(QQuickWindow *window)
{
    auto *clock =
        window ? window->findChild<FrameClock *>(QString(), Qt::FindDirectChildrenOnly) : nullptr;
    return clock && std::any_of(clock->m_items.begin(), clock->m_items.end(), [](Animated *a) {
               return dynamic_cast<Spring *>(a) != nullptr;
           });
}

FrameClock::FrameClock(QQuickWindow *window) : QObject(window), m_window(window)
{
    connect(window, &QQuickWindow::afterAnimating, this, &FrameClock::tick);
    connect(window, &QWindow::visibleChanged, this, &FrameClock::visibilityChanged);
    connect(window, &QQuickWindow::frameSwapped, this, &FrameClock::frameSwapped,
            Qt::DirectConnection);
}

void FrameClock::frameSwapped()
{
    if (m_awaitingFirstFrame.exchange(false))
        m_firstFrameAt.store(monotonicNow());
}

double FrameClock::secondsSinceLastFrame(double now) const
{
    if (m_awaitingFirstFrame.load())
        return 0;
    const double since = std::max(m_lastTick, m_firstFrameAt.load());
    return std::clamp(now - since, 0.0, kLongestFrameSeconds);
}

bool FrameClock::idle() const
{
    return std::none_of(m_items.begin(), m_items.end(), [](Animated *a) { return a; });
}

void FrameClock::add(Animated *animated)
{
    if (std::find(m_items.begin(), m_items.end(), animated) != m_items.end())
        return;
    const bool wasIdle = idle();
    m_items.push_back(animated);
    if (wasIdle && !m_ticking) {
        m_lastTick = -1;
        m_window->update();
    }
}

void FrameClock::remove(Animated *animated)
{
    auto it = std::find(m_items.begin(), m_items.end(), animated);
    if (it == m_items.end())
        return;
    if (m_ticking)
        *it = nullptr;
    else
        m_items.erase(it);
}

void FrameClock::tick()
{
    if (m_items.empty())
        return;
    const double now = monotonicNow();
    const double dt = m_lastTick < 0 ? kFirstFrameSeconds : secondsSinceLastFrame(now);
    m_lastTick = now;
    m_ticking = true;
    const size_t count = m_items.size();
    for (size_t i = 0; i < count; ++i) {
        Animated *animated = m_items[i];
        if (animated && !animated->advance(dt) && m_items[i] == animated)
            m_items[i] = nullptr;
    }
    m_ticking = false;
    std::erase(m_items, nullptr);
    if (!m_items.empty())
        m_window->update();
    else
        m_lastTick = -1;
}

void FrameClock::visibilityChanged(bool visible)
{
    m_awaitingFirstFrame.store(visible);
    if (visible) {
        if (!m_items.empty()) {
            m_lastTick = -1;
            m_window->update();
        }
        return;
    }
    m_ticking = true;
    for (Animated *&animated : m_items)
        if (animated && animated->finish())
            animated = nullptr;
    m_ticking = false;
    std::erase(m_items, nullptr);
}
