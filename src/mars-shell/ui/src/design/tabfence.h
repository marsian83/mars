#pragma once

#include <QQuickItem>
#include <QtQml/qqmlregistration.h>

class TabFence : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("TabFence is an attached property")
    QML_ATTACHED(TabFence)
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged)
public:
    explicit TabFence(QQuickItem *item) : QObject(item), m_item(item) {}
    static TabFence *qmlAttachedProperties(QObject *object);

    bool active() const;
    void setActive(bool active);

Q_SIGNALS:
    void activeChanged();

private:
    QQuickItem *m_item;
};
