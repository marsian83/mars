#include "wallclock.h"

#include <QCoreApplication>
#include <QDateTime>
#include <QJSEngine>
#include <QTimer>
#include <ctime>

#include "spring.h"

namespace {

constexpr time_t kSecondsPerMinute = 60;
constexpr time_t kSecondsPerDay = 24 * 60 * kSecondsPerMinute;
constexpr qint64 kTickAfterMinuteTurnsMs = 30;
constexpr size_t kFormattedMaxBytes = 128;

}

Clock *Clock::create(QQmlEngine *, QJSEngine *)
{
    static Clock *c = new Clock(QCoreApplication::instance());
    QJSEngine::setObjectOwnership(c, QJSEngine::CppOwnership);
    return c;
}

Clock::Clock(QObject *parent) : QObject(parent)
{
    m_minute = std::time(nullptr) / kSecondsPerMinute;
    m_day = localDay();
    armAtNextMinute();
}

qint64 Clock::localDay()
{
    const time_t now = std::time(nullptr);
    tm local;
    localtime_r(&now, &local);
    return (now + local.tm_gmtoff) / kSecondsPerDay;
}

void Clock::armAtNextMinute()
{
    const qint64 nowMs = QDateTime::currentMSecsSinceEpoch();
    const qint64 minuteMs = kSecondsPerMinute * 1000;
    const qint64 wait = minuteMs - nowMs % minuteMs + kTickAfterMinuteTurnsMs;
    QTimer::singleShot(std::chrono::milliseconds(wait), Qt::PreciseTimer, this, &Clock::fired);
}

void Clock::fired()
{
    m_minute = std::time(nullptr) / kSecondsPerMinute;
    Q_EMIT minuteChanged();
    if (const qint64 today = localDay(); today != m_day) {
        m_day = today;
        Q_EMIT dayChanged();
    }
    armAtNextMinute();
}

QString Clock::format(const QString &fmt, qint64) const
{
    const time_t now = std::time(nullptr);
    tm local;
    localtime_r(&now, &local);
    char formatted[kFormattedMaxBytes];
    const size_t length =
        std::strftime(formatted, sizeof formatted, fmt.toUtf8().constData(), &local);
    return QString::fromUtf8(formatted, qsizetype(length));
}

double Clock::monotonic() const
{
    return monotonicNow();
}
