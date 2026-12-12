#include "locksurface.h"

#include <QGuiApplication>
#include <QScreen>

#include "sessionlock.h"
#include "shell.h"
#include "webdesktop.h"

LockSurface::LockSurface(QObject *parent) : SurfaceItems(parent)
{
    connect(SessionLock::instance(), &SessionLock::stageChanged, this, [this] {
        QMetaObject::invokeMethod(this, &LockSurface::followLock, Qt::QueuedConnection);
    });
    connect(WebDesktop::instance(), &WebDesktop::sizeChanged, this, [this] {
        if (m_window)
            contentItem()->setSize(QSizeF(width(), height()));
        Q_EMIT sizeChanged();
    });
}

LockSurface::~LockSurface()
{
    destroyWindow();
}

void LockSurface::componentComplete()
{
    m_complete = true;
    contentItem()->setFlag(QQuickItem::ItemIsFocusScope);
    contentItem()->setSize(QSizeF(width(), height()));
    followLock();
}

void LockSurface::setOutput(const QString &output)
{
    if (output == m_output)
        return;
    m_output = output;
    Q_EMIT outputChanged();
    Q_EMIT sizeChanged();
}

QScreen *LockSurface::targetScreen() const
{
    return QGuiApplication::primaryScreen();
}

int LockSurface::width() const
{
    return WebDesktop::instance()->size().width();
}

int LockSurface::height() const
{
    return WebDesktop::instance()->size().height();
}

void LockSurface::followLock()
{
    if (!m_complete)
        return;
    if (!SessionLock::instance()->held()) {
        destroyWindow();
        return;
    }
    if (!m_window)
        createWindow();
}

void LockSurface::screenRemoved(QScreen *) {}

void LockSurface::createWindow()
{
    WebDesktop *desktop = WebDesktop::instance();
    m_window = desktop->window();
    contentItem()->setParentItem(desktop->layer(WebDesktop::Lock));
    contentItem()->setPosition(QPointF(0, 0));
    contentItem()->setSize(QSizeF(width(), height()));
    contentItem()->forceActiveFocus();
    m_swapped = false;
    connect(m_window, &QQuickWindow::frameSwapped, this, [this] {
        if (m_swapped || !m_window)
            return;
        m_swapped = true;
        QMetaObject::invokeMethod(this, &LockSurface::firstFrame, Qt::QueuedConnection);
    });
    m_window->update();
    Q_EMIT windowChanged();
    Q_EMIT sizeChanged();
    Q_EMIT activeChanged();
}

void LockSurface::destroyWindow()
{
    if (!m_window)
        return;
    disconnect(m_window, &QQuickWindow::frameSwapped, this, nullptr);
    contentItem()->setParentItem(nullptr);
    m_window = nullptr;
    Q_EMIT windowChanged();
    Q_EMIT sizeChanged();
    Q_EMIT activeChanged();
}
