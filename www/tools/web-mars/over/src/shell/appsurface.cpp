#include "appsurface.h"

#include <QEvent>
#include <QGuiApplication>
#include <QQuickWindow>

#include "backgroundeffect.h"
#include "shell.h"
#include "webdesktop.h"

namespace {

constexpr int kCascade = 28;
int g_opened = 0;

}

AppSurface::AppSurface(QObject *parent) : SurfaceItems(parent)
{
    connect(WebDesktop::instance(), &WebDesktop::activeAppChanged, this,
            &AppSurface::activeChanged);
    connect(WebDesktop::instance(), &WebDesktop::closeAppRequested, this,
            [this](QQuickItem *frame) {
                if (frame != contentItem())
                    return;
                WebDesktop::instance()->quietQuit();
                setShown(false);
                Q_EMIT closed();
            });
    connect(WebDesktop::instance(), &WebDesktop::appPressed, this,
            [this](QQuickItem *frame, QPointF at) {
                if (frame == contentItem())
                    Q_EMIT pressedAt(at);
            });
}

AppSurface::~AppSurface()
{
    destroyWindow();
}

void AppSurface::componentComplete()
{
    m_complete = true;
    contentItem()->setFlag(QQuickItem::ItemIsFocusScope);
    contentItem()->setSize(QSizeF(width(), height()));
    const auto followFrame = [this] {
        if (m_window)
            Q_EMIT sizeChanged();
    };
    connect(contentItem(), &QQuickItem::widthChanged, this, followFrame);
    connect(contentItem(), &QQuickItem::heightChanged, this, followFrame);
    sync();
}

void AppSurface::setName(const QString &n)
{
    if (n == m_name)
        return;
    m_name = n;
    Q_EMIT nameChanged();
}

void AppSurface::setTitle(const QString &t)
{
    if (t == m_title)
        return;
    m_title = t;
    Q_EMIT titleChanged();
}

void AppSurface::setImplicitWidth(int w)
{
    if (w == m_size.width())
        return;
    m_size.setWidth(w);
    contentItem()->setWidth(width());
    Q_EMIT sizeChanged();
}

void AppSurface::setImplicitHeight(int h)
{
    if (h == m_size.height())
        return;
    m_size.setHeight(h);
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

void AppSurface::setMinimumWidth(int w) { setLimit(m_minimum.rwidth(), w); }
void AppSurface::setMinimumHeight(int h) { setLimit(m_minimum.rheight(), h); }
void AppSurface::setMaximumWidth(int w) { setLimit(m_maximum.rwidth(), w); }
void AppSurface::setMaximumHeight(int h) { setLimit(m_maximum.rheight(), h); }

int AppSurface::width() const
{
    if (m_window)
        return int(contentItem()->width());
    return (m_last.isValid() ? m_last : m_size).width();
}

int AppSurface::height() const
{
    if (m_window)
        return int(contentItem()->height());
    return (m_last.isValid() ? m_last : m_size).height();
}

bool AppSurface::active() const
{
    return m_window && WebDesktop::instance()->activeApp() == contentItem();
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
    QMetaObject::invokeMethod(this, [this] {
        if (!m_shown)
            destroyWindow();
    }, Qt::QueuedConnection);
}

void AppSurface::raise(const QString &)
{
    if (m_window)
        WebDesktop::instance()->raiseApp(contentItem());
}

void AppSurface::fitToFocusedOutput(QSize wanted, QSize least, double mostShare, QSize room)
{
    const QSize output = WebDesktop::instance()->usable().size();
    const QSize most = QSize(int(output.width() * mostShare), int(output.height() * mostShare))
                           .expandedTo(least);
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
    WebDesktop *desktop = WebDesktop::instance();
    const QRect area = desktop->usable();
    const QSize size = QSize(width(), height()).boundedTo(area.size());
    m_window = desktop->window();
    QQuickItem *frame = contentItem();
    const int step = (g_opened++ % 6) * kCascade;
    frame->setParentItem(desktop->appHost());
    frame->setSize(size);
    frame->setPosition(QPointF(area.x() + (area.width() - size.width()) / 2 + step,
                               area.y() + (area.height() - size.height()) / 2 + step));
    frame->setClip(true);
    frame->setVisible(true);
    desktop->addApp(frame, this);
    Shell::instance()->setShown(m_name, true);
    Q_EMIT windowChanged();
    Q_EMIT sizeChanged();
    Q_EMIT activeChanged();
}

void AppSurface::destroyWindow()
{
    if (!m_window)
        return;
    m_last = contentItem()->size().toSize();
    WebDesktop::instance()->removeApp(contentItem());
    contentItem()->setParentItem(nullptr);
    m_window = nullptr;
    Q_EMIT windowChanged();
    Q_EMIT sizeChanged();
    Q_EMIT activeChanged();
}

bool AppSurface::eventFilter(QObject *o, QEvent *e)
{
    return QObject::eventFilter(o, e);
}
