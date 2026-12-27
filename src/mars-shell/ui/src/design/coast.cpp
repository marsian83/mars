#include "coast.h"

#include <QQuickWindow>
#include <algorithm>
#include <cmath>

#include "motion.h"

namespace {

constexpr double kContentPerFingerPixel = 2.5;
constexpr double kFrictionPerSecond = 2.0;
constexpr double kReducedFrictionPerSecond = 8.0;
constexpr double kRestSpeedPixelsPerSecond = 0.1;
constexpr double kSpeedWindowSeconds = 0.150;
constexpr double kBoostFloor = 0.33;
constexpr double kBoostCeiling = 1.0;
constexpr double kBoostMost = 6.0;

}

Coast::~Coast()
{
    if (m_clock)
        m_clock->remove(this);
}

void Coast::grab()
{
    halt(m_running ? m_speed : 0);
    m_strokes.clear();
}

double Coast::follow(double fingerTravel)
{
    const double travel = fingerTravel * kContentPerFingerPixel;
    remember(travel);
    return travel;
}

void Coast::release(double from)
{
    remember(0);
    const double launch = boosted(strokeSpeed());
    m_strokes.clear();
    m_caughtSpeed = 0;
    if (launch == 0)
        return;
    m_from = m_value = from;
    m_launchSpeed = m_speed = launch;
    m_elapsed = 0;
    m_friction = Motion::reduced() ? kReducedFrictionPerSecond : kFrictionPerSecond;
    QQuickWindow *window = windowOf(this);
    if (!window || !window->isVisible()) {
        finish();
        return;
    }
    if (m_clock && m_clock->parent() != window)
        m_clock->remove(this);
    m_clock = FrameClock::of(window);
    m_clock->add(this);
    m_running = true;
    Q_EMIT runningChanged();
}

double Coast::rest() const
{
    return m_from + m_launchSpeed / m_friction;
}

void Coast::shift(double by)
{
    m_from += by;
    m_value += by;
    Q_EMIT valueChanged();
}

void Coast::stop()
{
    halt(0);
}

void Coast::halt(double keptSpeed)
{
    m_caughtSpeed = keptSpeed;
    if (!m_running)
        return;
    m_speed = 0;
    if (m_clock)
        m_clock->remove(this);
    m_running = false;
    Q_EMIT valueChanged();
    Q_EMIT runningChanged();
}

void Coast::remember(double travel)
{
    const double now = monotonicNow();
    std::erase_if(m_strokes,
                  [now](const Stroke &stroke) { return stroke.at < now - kSpeedWindowSeconds; });
    m_strokes.push_back({travel, now});
}

double Coast::strokeSpeed() const
{
    if (m_strokes.size() < 2)
        return 0;
    const double span = m_strokes.back().at - m_strokes.front().at;
    if (span <= 0)
        return 0;
    double travel = 0;
    for (const Stroke &stroke : m_strokes)
        travel += stroke.travel;
    return travel / span;
}

double Coast::boosted(double speed) const
{
    const double caught = m_caughtSpeed;
    if (caught == 0 || (speed >= 0) != (caught >= 0) ||
        std::abs(speed) < std::abs(caught) * kBoostFloor)
        return speed;
    const double share = (speed - caught * kBoostFloor) / (caught * (kBoostCeiling - kBoostFloor));
    return speed + caught * std::min(share, kBoostMost);
}

bool Coast::advance(double dt)
{
    m_elapsed += dt;
    const double left = std::exp(-m_friction * m_elapsed);
    m_value = m_from + m_launchSpeed / m_friction * (1 - left);
    m_speed = m_launchSpeed * left;
    Q_EMIT valueChanged();
    if (!m_running)
        return false;
    if (std::abs(m_speed) >= kRestSpeedPixelsPerSecond)
        return true;
    m_speed = 0;
    m_running = false;
    Q_EMIT runningChanged();
    return false;
}

bool Coast::finish()
{
    m_value = rest();
    m_speed = 0;
    const bool wasRunning = m_running;
    m_running = false;
    Q_EMIT valueChanged();
    if (wasRunning)
        Q_EMIT runningChanged();
    return true;
}
