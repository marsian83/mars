#pragma once

#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;
class TopicData;

class PillLimit : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(bool active READ active NOTIFY changed)
public:
    static constexpr qreal kNoLimit = 0.5;

    static PillLimit *instance();
    static PillLimit *create(QQmlEngine *, QJSEngine *);

    bool active() const { return m_share < kNoLimit; }
    Q_INVOKABLE qreal held(qreal corner, qreal atDefault, qreal side) const;
    qreal atDefault(qreal minimum) const;

Q_SIGNALS:
    void changed();

private:
    explicit PillLimit(QObject *parent);
    void reload();

    QPointer<TopicData> m_topic;
    qreal m_share = kNoLimit;
    qreal m_growth = 1;
};
