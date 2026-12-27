#include "spring.h"

#include <QQuickWindow>
#include <cmath>
#include <numbers>

#include "motion.h"

namespace {

constexpr double kEnvelopeSettledDistance = 1e-3;

bool isFade(QPointF feel)
{
    static const QPointF fade = Feels::fade();
    return feel == fade;
}

}

Spring::Spring(QObject *parent) : QObject(parent)
{
    setFeel(Feels::glide());
}

Spring::~Spring()
{
    if (m_clock)
        m_clock->remove(this);
}

void Spring::setFeel(QPointF feel)
{
    if (feel == m_feel)
        return;
    m_feel = feel;
    motion::stiffness(feel.x(), feel.y(), m_k, m_c);
    Q_EMIT feelChanged();
}

void Spring::setPrecision(double precision)
{
    if (precision == m_precision)
        return;
    m_precision = precision;
    Q_EMIT precisionChanged();
}

double Spring::speedPeakingAt(double distance) const
{
    return distance * std::sqrt(m_k) * std::numbers::e;
}

void Spring::setValue(double value)
{
    m_valueSet = true;
    if (value == m_value)
        return;
    m_value = value;
    Q_EMIT valueChanged();
    if (m_complete && !atRest())
        start();
}

void Spring::setTarget(double target)
{
    if (target == m_target)
        return;
    m_target = target;
    Q_EMIT targetChanged();
    if (m_complete && !atRest())
        start();
}

void Spring::setSpeed(double speed)
{
    if (speed == m_speed)
        return;
    m_speed = speed;
    Q_EMIT valueChanged();
    if (m_complete && m_speed != 0)
        start();
}

void Spring::jump(double value)
{
    const bool moved = value != m_value || m_speed != 0;
    const bool retargeted = value != m_target;
    m_value = m_target = value;
    m_speed = 0;
    if (retargeted)
        Q_EMIT targetChanged();
    if (moved)
        Q_EMIT valueChanged();
    stop();
}

void Spring::stop()
{
    m_speed = 0;
    if (!m_running)
        return;
    if (m_clock)
        m_clock->remove(this);
    m_running = false;
    Q_EMIT runningChanged();
}

void Spring::componentComplete()
{
    m_complete = true;
    if (m_valueSet) {
        if (m_value != m_target)
            start();
        return;
    }
    if (m_value != m_target) {
        m_value = m_target;
        Q_EMIT valueChanged();
    }
}

void Spring::start()
{
    if (m_running)
        return;
    QQuickWindow *window = windowOf(this);
    if (!presenting(window)) {
        m_value = m_target;
        m_speed = 0;
        Q_EMIT valueChanged();
        Q_EMIT settled();
        return;
    }
    if (m_clock && m_clock->parent() != window)
        m_clock->remove(this);
    m_clock = FrameClock::of(window);
    m_clock->add(this);
    m_running = true;
    Q_EMIT runningChanged();
}

bool Spring::advance(double dt)
{
    if (Motion::reduced())
        return advanceReduced(dt);
    const bool moving = motion::step(m_value, m_speed, m_target, m_k, m_c, dt, m_precision);
    Q_EMIT valueChanged();
    if (moving)
        return true;
    return arrive();
}

bool Spring::arrive()
{
    m_running = false;
    Q_EMIT runningChanged();
    Q_EMIT settled();
    return m_running;
}

bool Spring::advanceReduced(double dt)
{
    if (isFade(m_feel))
        motion::step(m_value, m_speed, m_target, m_k, m_c, dt, m_precision);
    else if (m_essential)
        motion::approach(m_value, m_speed, m_target, m_feel.x(), dt, m_precision);
    else
        land();
    Q_EMIT valueChanged();
    if (!m_running || !atRest())
        return m_running;
    return arrive();
}

void Spring::land()
{
    m_value = m_target;
    m_speed = 0;
}

bool Spring::finish()
{
    m_value = m_target;
    m_speed = 0;
    m_running = false;
    Q_EMIT valueChanged();
    Q_EMIT runningChanged();
    Q_EMIT settled();
    return true;
}

Envelope::~Envelope()
{
    if (m_clock)
        m_clock->remove(this);
}

void Envelope::setTarget(double target)
{
    if (target == m_target)
        return;
    m_target = target;
    Q_EMIT targetChanged();
    if (m_running || target == m_value)
        return;
    QQuickWindow *window = windowOf(this);
    if (!presenting(window)) {
        jump(target);
        return;
    }
    m_clock = FrameClock::of(window);
    m_clock->add(this);
    m_running = true;
}

void Envelope::jump(double value)
{
    m_value = m_target = value;
    if (m_running && m_clock)
        m_clock->remove(this);
    m_running = false;
    Q_EMIT valueChanged();
    Q_EMIT targetChanged();
}

bool Envelope::advance(double dt)
{
    const double timeConstant = m_target > m_value ? m_feel.x() : m_feel.y();
    m_value += (m_target - m_value) * (1 - std::exp(-dt / timeConstant));
    bool moving = true;
    if (std::abs(m_target - m_value) < kEnvelopeSettledDistance) {
        m_value = m_target;
        moving = false;
        m_running = false;
    }
    Q_EMIT valueChanged();
    return moving;
}

bool Envelope::finish()
{
    m_value = m_target;
    m_running = false;
    Q_EMIT valueChanged();
    return true;
}
