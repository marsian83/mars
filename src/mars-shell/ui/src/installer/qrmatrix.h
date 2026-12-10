#pragma once

#include <QObject>
#include <QStringList>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;

class QrMatrix : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
public:
    static QrMatrix *create(QQmlEngine *, QJSEngine *);

    Q_INVOKABLE QStringList rowsOf(const QString &text) const;

private:
    explicit QrMatrix(QObject *parent = nullptr);
};
