#include "keygrab.h"

KeyGrab::KeyGrab(QQuickItem *parent) : QQuickItem(parent) {}

KeyGrab::~KeyGrab() = default;

void KeyGrab::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    Q_EMIT activeChanged();
}

void KeyGrab::holdWhereWanted() {}
