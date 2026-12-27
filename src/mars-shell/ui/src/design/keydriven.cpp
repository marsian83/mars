#include "keydriven.h"

#include <QCoreApplication>
#include <QKeyEvent>

void KeyDriven::setWindow(QQuickWindow *window)
{
    if (window == m_window)
        return;
    if (m_window)
        m_window->removeEventFilter(this);
    m_window = window;
    if (window)
        window->installEventFilter(this);
    turn(false);
    Q_EMIT windowChanged();
}

bool KeyDriven::steers(int key) const
{
    switch (key) {
    case Qt::Key_Tab:
    case Qt::Key_Backtab:
        return true;
    case Qt::Key_Up:
    case Qt::Key_Down:
    case Qt::Key_Left:
    case Qt::Key_Right:
    case Qt::Key_Return:
    case Qt::Key_Enter:
    case Qt::Key_Space:
        break;
    default:
        return false;
    }
    const QQuickItem *focused = m_window->activeFocusItem();
    return !focused || !focused->flags().testFlag(QQuickItem::ItemAcceptsInputMethod);
}

bool KeyDriven::eventFilter(QObject *watched, QEvent *event)
{
    switch (event->type()) {
    case QEvent::KeyPress: {
        auto *press = static_cast<QKeyEvent *>(event);
        if (!m_delivering && steers(press->key())) {
            turn(true);
            if (!press->isAutoRepeat())
                Q_EMIT steered();
        }
        if (m_delivering || (press->key() != Qt::Key_Tab && press->key() != Qt::Key_Backtab))
            break;
        deliverTab(watched, press);
        return true;
    }
    case QEvent::MouseButtonPress:
    case QEvent::MouseButtonDblClick:
    case QEvent::TouchBegin:
    case QEvent::TabletPress:
    case QEvent::Wheel:
        turn(false);
        break;
    default:
        break;
    }
    return QObject::eventFilter(watched, event);
}

void KeyDriven::deliverTab(QObject *window, QKeyEvent *event)
{
    const QPointer<QQuickItem> from = m_window->activeFocusItem();
    m_delivering = true;
    QCoreApplication::sendEvent(window, event);
    m_delivering = false;
    if (m_window && m_window->activeFocusItem() != from)
        Q_EMIT tabbed(from, event->key() == Qt::Key_Tab ? 1 : -1);
}

void KeyDriven::turn(bool on)
{
    if (on == m_on)
        return;
    m_on = on;
    Q_EMIT onChanged();
}
