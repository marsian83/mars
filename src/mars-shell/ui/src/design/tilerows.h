#pragma once

#include <QObject>
#include <QSizeF>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

class TileRows : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
public:
    explicit TileRows(QObject *parent = nullptr) : QObject(parent) {}

    Q_INVOKABLE QVariantMap plan(const QVariantList &sizes, QSizeF room,
                                 const QVariantMap &look) const;
};
