#include "layersurface.h"

#include <QGuiApplication>
#include <QQuickWindow>
#include <QScreen>

#include "backgroundeffect.h"
#include "shell.h"
#include "webdesktop.h"

namespace {

WebDesktop::Layer deskLayer(LayerSurface::Layer layer)
{
    switch (layer) {
    case LayerSurface::Background: return WebDesktop::Background;
    case LayerSurface::Bottom: return WebDesktop::Bottom;
    case LayerSurface::Top: return WebDesktop::Top;
    case LayerSurface::Overlay: return WebDesktop::Overlay;
    }
    return WebDesktop::Overlay;
}

}

LayerSurface::LayerSurface(QObject *parent)
    : SurfaceItems(parent)
{
    Shell::instance()->addSurface(this);
    contentItem()->setFlag(QQuickItem::ItemIsFocusScope);
    connect(WebDesktop::instance(), &WebDesktop::usableChanged, this, [this] {
        if (m_window)
            configure();
    });
}

LayerSurface::~LayerSurface()
{
    Shell::instance()->removeSurface(this);
    destroyWindow();
}

void LayerSurface::componentComplete()
{
    m_complete = true;
    contentItem()->setSize(QSizeF(width(), height()));
    sync();
}

template <typename T> void LayerSurface::setConfig(T &member, const T &value)
{
    if (member == value)
        return;
    member = value;
    configure();
    Q_EMIT configChanged();
}

void LayerSurface::setName(const QString &n) { setConfig(m_name, n); }
void LayerSurface::setLayer(Layer l) { setConfig(m_layer, l); }
void LayerSurface::setAnchors(int a) { setConfig(m_anchors, a); }
void LayerSurface::setExclusiveZone(int z) { setConfig(m_zone, z); }
void LayerSurface::setKeyboard(Keyboard k)
{
    if (k == KeyboardNone)
        m_takingKeyboard = false;
    contentItem()->setProperty("marsKeys", k != KeyboardNone);
    setConfig(m_keyboard, k);
}

void LayerSurface::takeKeyboard()
{
    if (m_window)
        contentItem()->forceActiveFocus();
}

void LayerSurface::keyboardArrived() {}

void LayerSurface::setMargins(const QMargins &margins)
{
    if (margins == m_margins)
        return;
    m_margins = margins;
    configure();
    Q_EMIT marginsChanged();
}

void LayerSurface::setMarginTop(int v)
{
    setMargins({m_margins.left(), v, m_margins.right(), m_margins.bottom()});
}

void LayerSurface::setMarginLeft(int v)
{
    setMargins({v, m_margins.top(), m_margins.right(), m_margins.bottom()});
}

void LayerSurface::setMarginRight(int v)
{
    setMargins({m_margins.left(), m_margins.top(), v, m_margins.bottom()});
}

void LayerSurface::setMarginBottom(int v)
{
    setMargins({m_margins.left(), m_margins.top(), m_margins.right(), v});
}

void LayerSurface::setImplicitWidth(int w)
{
    if (w == m_size.width())
        return;
    m_size.setWidth(w);
    configure();
    contentItem()->setWidth(width());
    Q_EMIT implicitSizeChanged();
    Q_EMIT sizeChanged();
}

void LayerSurface::setImplicitHeight(int h)
{
    if (h == m_size.height())
        return;
    m_size.setHeight(h);
    configure();
    contentItem()->setHeight(height());
    Q_EMIT implicitSizeChanged();
    Q_EMIT sizeChanged();
}

void LayerSurface::setOutput(const QString &o)
{
    if (o == m_output)
        return;
    m_output = o;
    Q_EMIT outputChanged();
}

void LayerSurface::followOutput() {}

QString LayerSurface::targetName() const
{
    return m_output;
}

void LayerSurface::setShown(bool s)
{
    if (s == m_shown)
        return;
    m_shown = s;
    contentItem()->setOpacity(s ? 1 : 0);
    Q_EMIT shownChanged();
    if (s) {
        sync();
        return;
    }
    QMetaObject::invokeMethod(
        this,
        [this] {
            if (m_shown)
                return;
            if (m_keepWindow && m_window)
                hideWindow();
            else
                destroyWindow();
        },
        Qt::QueuedConnection);
}

void LayerSurface::setKeepWindow(bool k)
{
    if (k == m_keepWindow)
        return;
    m_keepWindow = k;
    Q_EMIT configChanged();
    if (!k && m_window && !m_shown)
        destroyWindow();
}

void LayerSurface::setLowLatency(bool l)
{
    if (l == m_lowLatency)
        return;
    m_lowLatency = l;
    Q_EMIT configChanged();
}

void LayerSurface::hideWindow()
{
    contentItem()->setVisible(false);
    WebDesktop::instance()->release(this);
}

void LayerSurface::setInputTransparent(bool t)
{
    if (t == m_inputTransparent)
        return;
    m_inputTransparent = t;
    contentItem()->setEnabled(!t);
    Q_EMIT configChanged();
}

int LayerSurface::width() const
{
    if ((m_anchors & AnchorLeft) && (m_anchors & AnchorRight)) {
        const QRect area = m_zone == 0 ? WebDesktop::instance()->usable()
                                       : QRect(QPoint(), screenSize());
        return area.width() - m_margins.left() - m_margins.right();
    }
    return m_size.width();
}

int LayerSurface::height() const
{
    if ((m_anchors & AnchorTop) && (m_anchors & AnchorBottom)) {
        const QRect area = m_zone == 0 ? WebDesktop::instance()->usable()
                                       : QRect(QPoint(), screenSize());
        return area.height() - m_margins.top() - m_margins.bottom();
    }
    return m_size.height();
}

QScreen *LayerSurface::targetScreen() const
{
    return QGuiApplication::primaryScreen();
}

QSize LayerSurface::screenSize() const
{
    return WebDesktop::instance()->size();
}

QString LayerSurface::screenName() const
{
    return m_output;
}

void LayerSurface::screensChanged()
{
    Q_EMIT outputChanged();
}

void LayerSurface::screenResized()
{
    configure();
    Q_EMIT outputChanged();
}

void LayerSurface::sync()
{
    if (!m_complete)
        return;
    if (!m_shown) {
        if (m_window && !m_keepWindow)
            destroyWindow();
        return;
    }
    if (!m_window) {
        createWindow();
    } else if (!contentItem()->isVisible()) {
        contentItem()->setVisible(true);
        configure();
    }
}

void LayerSurface::createWindow()
{
    WebDesktop *desktop = WebDesktop::instance();
    m_window = desktop->window();
    m_screen = targetScreen();
    contentItem()->setProperty("marsKeys", m_keyboard != KeyboardNone);
    contentItem()->setParentItem(desktop->layer(deskLayer(m_layer)));
    contentItem()->setVisible(true);
    configure();
    m_swapped = false;
    connect(
        m_window, &QQuickWindow::frameSwapped, this,
        [this] {
            if (m_swapped || !m_window)
                return;
            m_swapped = true;
            QMetaObject::invokeMethod(this, &LayerSurface::firstFrame, Qt::QueuedConnection);
        });
    m_window->update();
    if (m_keyboard == KeyboardExclusive)
        contentItem()->forceActiveFocus();
    Q_EMIT windowChanged();
    Q_EMIT sizeChanged();
}

void LayerSurface::destroyWindow()
{
    if (!m_window)
        return;
    disconnect(m_window, &QQuickWindow::frameSwapped, this, nullptr);
    contentItem()->setParentItem(nullptr);
    m_window = nullptr;
    m_screen = nullptr;
    WebDesktop::instance()->release(this);
    contentItem()->setSize(QSizeF(width(), height()));
    Q_EMIT windowChanged();
    Q_EMIT sizeChanged();
}

void LayerSurface::configure()
{
    if (!m_window)
        return;
    WebDesktop *desktop = WebDesktop::instance();
    contentItem()->setProperty("marsKeys", m_keyboard != KeyboardNone);
    if (contentItem()->parentItem() != desktop->layer(deskLayer(m_layer)))
        contentItem()->setParentItem(desktop->layer(deskLayer(m_layer)));
    desktop->reserve(this, m_anchors, m_zone);
    const QRect area = m_zone == 0 ? desktop->usable() : QRect(QPoint(), screenSize());
    const int w = width(), h = height();
    int x, y;
    if (m_anchors & AnchorLeft)
        x = area.left() + m_margins.left();
    else if (m_anchors & AnchorRight)
        x = area.right() + 1 - w - m_margins.right();
    else
        x = area.left() + (area.width() - w) / 2;
    if (m_anchors & AnchorTop)
        y = area.top() + m_margins.top();
    else if (m_anchors & AnchorBottom)
        y = area.bottom() + 1 - h - m_margins.bottom();
    else
        y = area.top() + (area.height() - h) / 2;
    const QSizeF before = contentItem()->size();
    contentItem()->setPosition(QPointF(x, y));
    contentItem()->setSize(QSizeF(w, h));
    if (before != contentItem()->size())
        Q_EMIT sizeChanged();
}

void LayerSurface::setInputItems(const QList<QQuickItem *> &items)
{
    m_inputItems.clear();
    for (QQuickItem *item : items)
        m_inputItems.append(item);
}

std::optional<QRegion> LayerSurface::inputRegion() const
{
    return std::nullopt;
}

void LayerSurface::applyInput() {}

void LayerSurface::followInput() {}
