#pragma once

#include <QObject>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;

class Motion : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(bool reduced READ reduced NOTIFY reducedChanged)
public:
    static Motion *instance();
    static Motion *create(QQmlEngine *, QJSEngine *);

    static bool reduced() { return s_reduced; }
    void setReduced(bool reduced);

Q_SIGNALS:
    void reducedChanged();

private:
    explicit Motion(QObject *parent) : QObject(parent) {}

    static inline bool s_reduced = false;
};
