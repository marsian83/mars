#pragma once

#include <QObject>
#include <QtQml/qqmlregistration.h>

class Concentric : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Concentric is an attached property")
    QML_ATTACHED(Concentric)
    Q_PROPERTY(qreal radius MEMBER m_radius)
    Q_PROPERTY(qreal defaultRadius MEMBER m_radius)

public:
    using QObject::QObject;
    static Concentric *qmlAttachedProperties(QObject *object) { return new Concentric(object); }

private:
    qreal m_radius = 0;
};
