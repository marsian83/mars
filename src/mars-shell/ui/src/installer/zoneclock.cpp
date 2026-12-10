#include "zoneclock.h"

#include <QCoreApplication>
#include <QDateTime>
#include <QJSEngine>
#include <QLocale>
#include <QTimeZone>
#include <cstdlib>

using namespace Qt::StringLiterals;

namespace {

constexpr qint64 kSecondsPerMinute = 60;
constexpr int kSecondsPerHour = 3600;

QDateTime at(const QString &zone, qint64 minute)
{
    return QDateTime::fromSecsSinceEpoch(minute * kSecondsPerMinute, QTimeZone(zone.toUtf8()));
}

}

ZoneClock *ZoneClock::create(QQmlEngine *, QJSEngine *)
{
    static ZoneClock *clock = new ZoneClock(QCoreApplication::instance());
    QJSEngine::setObjectOwnership(clock, QJSEngine::CppOwnership);
    return clock;
}

ZoneClock::ZoneClock(QObject *parent) : QObject(parent) {}

QString ZoneClock::timeIn(const QString &zone, qint64 minute) const
{
    return QLocale().toString(at(zone, minute).time(), QLocale::ShortFormat);
}

QString ZoneClock::dayIn(const QString &zone, qint64 minute) const
{
    return QLocale().toString(at(zone, minute).date(), u"dddd d MMMM"_s);
}

QString ZoneClock::offsetOf(const QString &zone, qint64 minute) const
{
    return offsetText(at(zone, minute).offsetFromUtc());
}

QString ZoneClock::offsetText(int seconds)
{
    if (seconds == 0)
        return u"UTC"_s;
    const int hours = std::abs(seconds) / kSecondsPerHour;
    const int minutes = std::abs(seconds) % kSecondsPerHour / int(kSecondsPerMinute);
    const QString sign = seconds < 0 ? u"−"_s : u"+"_s;
    return minutes == 0 ? u"UTC%1%2"_s.arg(sign).arg(hours)
                        : u"UTC%1%2:%3"_s.arg(sign).arg(hours).arg(minutes, 2, 10, QChar(u'0'));
}
