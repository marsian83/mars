#include "appsurface.h"

#include <QEvent>
#include <QGuiApplication>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QScreen>
#include <QSurfaceFormat>
#include <QtGui/qpa/qplatformwindow_p.h>
#include <QtWaylandClient/private/qwaylandshellsurface_p.h>
#include <QtWaylandClient/private/qwaylandwindow_p.h>

#include "backgroundeffect.h"
#include "launch.h"
#include "movablewindow.h"
#include "shell.h"
#include "spring.h"

namespace {

void keepAppId(QWindow *window, const QString &appId)
{
    using Native = QNativeInterface::Private::QWaylandWindow;
    auto *native = window->nativeInterface<Native>();
    if (!native)
        return;
    QObject::connect(native, &Native::surfaceRoleCreated, window, [window, appId] {
        static_cast<QtWaylandClient::QWaylandWindow *>(window->handle())
            ->shellSurface()
            ->setAppId(appId);
    });
}

}

AppSurface::AppSurface(QObject *parent) : SurfaceItems(parent) {}

AppSurface::~AppSurface()
{
    destroyWindow();
}

void AppSurface::componentComplete()
{
    m_complete = true;
    contentItem()->setSize(QSizeF(width(), height()));
    sync();
}

void AppSurface::setName(const QString &n)
{
    if (n == m_name)
        return;
    m_name = n;
    if (m_window)
        m_window->setObjectName(n);
    Q_EMIT nameChanged();
}

void AppSurface::setTitle(const QString &t)
{
    if (t == m_title)
        return;
    m_title = t;
    if (m_window)
        m_window->setTitle(t);
    Q_EMIT titleChanged();
}

void AppSurface::setImplicitWidth(int w)
{
    if (w == m_size.width())
        return;
    m_size.setWidth(w);
    if (!m_window)
        contentItem()->setWidth(width());
    Q_EMIT sizeChanged();
}

void AppSurface::setImplicitHeight(int h)
{
    if (h == m_size.height())
        return;
    m_size.setHeight(h);
    if (!m_window)
        contentItem()->setHeight(height());
    Q_EMIT sizeChanged();
}

void AppSurface::setLimit(int &member, int value)
{
    if (value == member)
        return;
    member = value;
    Q_EMIT limitsChanged();
}

void AppSurface::setBlurAreasOnly(bool only)
{
    if (only == m_blurAreasOnly)
        return;
    m_blurAreasOnly = only;
    Q_EMIT blurAreasOnlyChanged();
}

void AppSurface::setMinimumWidth(int w)
{
    setLimit(m_minimum.rwidth(), w);
}

void AppSurface::setMinimumHeight(int h)
{
    setLimit(m_minimum.rheight(), h);
}

void AppSurface::setMaximumWidth(int w)
{
    setLimit(m_maximum.rwidth(), w);
}

void AppSurface::setMaximumHeight(int h)
{
    setLimit(m_maximum.rheight(), h);
}

int AppSurface::width() const
{
    return m_window ? m_window->width() : (m_last.isValid() ? m_last : m_size).width();
}

int AppSurface::height() const
{
    return m_window ? m_window->height() : (m_last.isValid() ? m_last : m_size).height();
}

bool AppSurface::active() const
{
    return m_window && m_window->isActive();
}

void AppSurface::setShown(bool s)
{
    if (s == m_shown)
        return;
    m_shown = s;
    Q_EMIT shownChanged();
    if (s) {
        sync();
        return;
    }
    QMetaObject::invokeMethod(
        this,
        [this] {
            if (!m_shown)
                destroyWindow();
        },
        Qt::QueuedConnection);
}

void AppSurface::raise(const QString &activationToken)
{
    if (m_window) {
        m_window->raise();
        m_window->requestActivate();
        activateWindow(m_window, activationToken);
    }
}

void AppSurface::fitToFocusedOutput(QSize wanted, QSize least, double mostShare, QSize room)
{
    QScreen *screen = Shell::screenNamed(Shell::instance()->focusedOutput());
    if (!screen)
        screen = QGuiApplication::primaryScreen();
    const QSize output = screen ? screen->geometry().size() : least;
    const QSize most =
        QSize(int(output.width() * mostShare), int(output.height() * mostShare)).expandedTo(least);
    const QSize fitted = wanted.expandedTo(least).boundedTo(most);
    setLimit(m_minimum.rwidth(), least.width() + room.width());
    setLimit(m_minimum.rheight(), least.height() + room.height());
    setLimit(m_maximum.rwidth(), most.width() + room.width());
    setLimit(m_maximum.rheight(), most.height() + room.height());
    setImplicitWidth(fitted.width() + room.width());
    setImplicitHeight(fitted.height() + room.height());
}

void AppSurface::sync()
{
    if (!m_complete)
        return;
    if (m_shown && !m_window)
        createWindow();
    else if (!m_shown && m_window)
        destroyWindow();
}

void AppSurface::createWindow()
{
    auto *window = new MovableWindow;
    window->setMoveBand(m_moveBand);
    connect(this, &AppSurface::moveBandChanged, window,
            [this, window] { window->setMoveBand(m_moveBand); });
    connect(window, &MovableWindow::menuAsked, this, &AppSurface::menuAsked);
    m_window = window;
    QSurfaceFormat format = m_window->requestedFormat();
    format.setAlphaBufferSize(8);
    m_window->setFormat(format);
    m_window->setObjectName(m_name);
    m_window->setTitle(m_title);
    m_window->setColor(Qt::transparent);
    m_window->setMinimumSize(m_minimum);
    m_window->setMaximumSize(m_maximum);
    m_window->resize(m_last.isValid() ? m_last : m_size);
    m_window->installEventFilter(this);
    contentItem()->setParentItem(m_window->contentItem());
    contentItem()->setSize(m_window->size());
    connect(m_window, &QWindow::widthChanged, this, [this](int w) {
        contentItem()->setWidth(w);
        Q_EMIT sizeChanged();
    });
    connect(m_window, &QWindow::heightChanged, this, [this](int h) {
        contentItem()->setHeight(h);
        Q_EMIT sizeChanged();
    });
    connect(m_window, &QWindow::activeChanged, this, &AppSurface::activeChanged);
    FrameClock::attach(m_window);
    if (QQmlEngine *engine = qmlEngine(this);
        m_incubatesInFrames && engine && !engine->incubationController())
        engine->setIncubationController(m_window->incubationController());
    m_window->create();
    if (!m_appId.isEmpty())
        keepAppId(m_window, m_appId);
    if (m_blurAreasOnly)
        m_background = std::make_unique<BackgroundEffect>(m_window);
    m_window->setVisible(true);
    Q_EMIT windowChanged();
    Q_EMIT sizeChanged();
}

void AppSurface::destroyWindow()
{
    if (!m_window)
        return;
    m_last = m_window->size();
    m_window->removeEventFilter(this);
    m_window->setVisible(false);
    m_background.reset();
    contentItem()->setParentItem(nullptr);
    QQuickWindow *w = std::exchange(m_window, nullptr);
    delete w;
    contentItem()->setSize(QSizeF(width(), height()));
    Shell::instance()->scheduleTrim();
    Q_EMIT windowChanged();
    Q_EMIT sizeChanged();
    Q_EMIT activeChanged();
}

bool AppSurface::eventFilter(QObject *o, QEvent *e)
{
    if (o == m_window && e->type() == QEvent::Close && e->spontaneous()) {
        e->ignore();
        QMetaObject::invokeMethod(
            this,
            [this] {
                setShown(false);
                Q_EMIT closed();
            },
            Qt::QueuedConnection);
        return true;
    }
    return QObject::eventFilter(o, e);
}
