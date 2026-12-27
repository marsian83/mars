#include "tabfence.h"

#include <QtQuick/private/qquickitem_p.h>

TabFence *TabFence::qmlAttachedProperties(QObject *object)
{
    auto *item = qobject_cast<QQuickItem *>(object);
    return item ? new TabFence(item) : nullptr;
}

bool TabFence::active() const
{
    return QQuickItemPrivate::get(m_item)->isTabFence;
}

void TabFence::setActive(bool active)
{
    if (active == this->active())
        return;
    QQuickItemPrivate::get(m_item)->isTabFence = active;
    Q_EMIT activeChanged();
}
