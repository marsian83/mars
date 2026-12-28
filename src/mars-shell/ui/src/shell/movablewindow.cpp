#include "movablewindow.h"

#include <algorithm>
#include <utility>

#include <QGuiApplication>
#include <QMouseEvent>
#include <QStyleHints>
#include <QtGui/private/qpointingdevice_p.h>
#include <QtQuick/private/qquickflickable_p.h>
#include <QtQuick/private/qquickpointhandler_p.h>
#include <QtQuick/private/qquicktaphandler_p.h>

bool MovableWindow::event(QEvent *event)
{
    if (event->type() == QEvent::MouseMove) {
        const auto &motion = *static_cast<QMouseEvent *>(event);
        if (startsMove(motion)) {
            m_held = false;
            takeFromItems(motion);
            startSystemMove();
            return true;
        }
    }
    const bool handled = QQuickWindow::event(event);
    switch (event->type()) {
    case QEvent::MouseButtonPress: {
        const auto &press = *static_cast<QMouseEvent *>(event);
        m_earlierPressUnclaimed = m_pressUnclaimed;
        m_pressUnclaimed = press.button() == Qt::LeftButton && isUnclaimed(press);
        m_held = m_pressUnclaimed;
        m_menuPressed = asksForMenu(press);
        m_pressedAt = press.scenePosition();
        break;
    }
    case QEvent::MouseButtonDblClick:
        if (m_pressUnclaimed && m_earlierPressUnclaimed)
            toggleMaximized();
        break;
    case QEvent::MouseButtonRelease: {
        const auto &release = *static_cast<QMouseEvent *>(event);
        m_held = false;
        if (release.button() == Qt::RightButton && std::exchange(m_menuPressed, false) &&
            !hasDragged(release))
            Q_EMIT menuAsked(m_pressedAt);
        break;
    }
    default:
        break;
    }
    return handled;
}

bool MovableWindow::isUnclaimed(const QMouseEvent &press) const
{
    if (press.scenePosition().y() >= m_moveBand)
        return false;
    const QEventPoint &point = press.points().constFirst();
    const QObject *grabber = press.exclusiveGrabber(point);
    const auto watchers = press.passiveGrabbers(point);
    if (grabber && !qobject_cast<const QQuickFlickable *>(grabber))
        return false;
    if (press.button() != Qt::LeftButton)
        return watchers.isEmpty();
    return std::all_of(watchers.cbegin(), watchers.cend(), [](const QPointer<QObject> &watcher) {
        return qobject_cast<QQuickPointHandler *>(watcher.data()) ||
               qobject_cast<QQuickTapHandler *>(watcher.data());
    });
}

bool MovableWindow::asksForMenu(const QMouseEvent &press) const
{
    const bool overText = cursor().shape() == Qt::IBeamCursor;
    return press.button() == Qt::RightButton && !overText && isUnclaimed(press);
}

bool MovableWindow::hasDragged(const QMouseEvent &motion) const
{
    return (motion.scenePosition() - m_pressedAt).manhattanLength() >=
           QGuiApplication::styleHints()->startDragDistance();
}

bool MovableWindow::startsMove(const QMouseEvent &motion) const
{
    return m_held && motion.buttons() == Qt::LeftButton && hasDragged(motion);
}

void MovableWindow::takeFromItems(const QMouseEvent &motion)
{
    if (QQuickItem *grabber = mouseGrabberItem())
        grabber->ungrabMouse();
    auto *device =
        QPointingDevicePrivate::get(const_cast<QPointingDevice *>(motion.pointingDevice()));
    const auto watchers = motion.passiveGrabbers(motion.points().constFirst());
    for (const QPointer<QObject> &watcher : watchers)
        device->removeGrabber(watcher.data(), true);
}

void MovableWindow::toggleMaximized()
{
    m_held = false;
    setWindowStates(windowStates() & ~Qt::WindowMaximized);
}
