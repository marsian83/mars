#pragma once

#include <QObject>
#include <QString>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;

class ZoneClock : public QObject
{
    Q_OBJECT
    QML_NAMED_ELEMENT(Zones)
    QML_SINGLETON
public:
    static ZoneClock *create(QQmlEngine *, QJSEngine *);

    Q_INVOKABLE QString timeIn(const QString &zone, qint64 minute) const;
    Q_INVOKABLE QString dayIn(const QString &zone, qint64 minute) const;
    Q_INVOKABLE QString offsetOf(const QString &zone, qint64 minute) const;
    static QString offsetText(int secondsFromUtc);

private:
    explicit ZoneClock(QObject *parent = nullptr);
};
