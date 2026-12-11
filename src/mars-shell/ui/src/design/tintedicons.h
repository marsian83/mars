#pragma once

#include <QByteArray>
#include <QHash>
#include <QMutex>
#include <QString>

class TintedIcons
{
public:
    static TintedIcons &instance();

    void read(const QString &file);
    bool holds(const QString &name);
    QByteArray svg(const QString &name);

private:
    TintedIcons() = default;

    QMutex m_lock;
    QHash<QString, QByteArray> m_svgs;
};
