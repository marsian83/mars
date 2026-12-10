#include "layersurface.h"

#include <LayerShellQt/Window>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QScreen>
#include <utility>

#include "backgroundeffect.h"
#include "framepacer.h"
#include "frametiming.h"
#include "shell.h"
#include "spring.h"

LayerSurface::LayerSurface(QObject *parent)
    : SurfaceItems(parent)
{
    Shell::instance()->addSurface(this);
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
    setConfig(m_keyboard, k);
}

void LayerSurface::setLeaving(bool leaving)
{
    if (leaving == m_leaving)
        return;
    m_leaving = leaving;
    if (!leaving && std::exchange(m_keyboardReleased, false))
        configure();
    updateHoldsKeyboardWhileLeaving();
    Q_EMIT leavingChanged();
}

void LayerSurface::releaseKeyboardIfLeaving()
{
    if (!m_leaving || m_keyboardReleased)
        return;
    m_keyboardReleased = true;
    configure();
}

void LayerSurface::updateHoldsKeyboardWhileLeaving()
{
    const bool holds = m_leaving && m_window && m_window->isActive();
    if (std::exchange(m_holdsKeyboardWhileLeaving, holds) && !holds)
        Shell::instance()->leavingLayerLostKeyboard();
}

void LayerSurface::takeKeyboard()
{
    if (m_takingKeyboard || (m_window && m_window->isActive()))
        return;
    m_takingKeyboard = true;
    configure();
}

void LayerSurface::keyboardArrived()
{
    if (!m_takingKeyboard || !m_window->isActive())
        return;
    m_takingKeyboard = false;
    configure();
}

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
    if (m_window)
        m_window->resize(std::max(1, w), m_window->height());
    else
        contentItem()->setWidth(width());
    Q_EMIT implicitSizeChanged();
    Q_EMIT sizeChanged();
}

void LayerSurface::setImplicitHeight(int h)
{
    if (h == m_size.height())
        return;
    m_size.setHeight(h);
    if (m_window)
        m_window->resize(m_window->width(), std::max(1, h));
    else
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
    QMetaObject::invokeMethod(this, &LayerSurface::followOutput, Qt::QueuedConnection);
}

void LayerSurface::followOutput()
{
    if (m_window && m_screen && m_screen->name() != targetName())
        destroyWindow();
    sync();
}

QString LayerSurface::targetName() const
{
    if (!m_output.isEmpty())
        return m_output;
    const QString pinned = Shell::instance()->pinnedOutput();
    return pinned.isEmpty() ? Shell::instance()->focusedOutput() : pinned;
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

bool LayerSurface::eventFilter(QObject *watched, QEvent *event)
{
    switch (event->type()) {
    case QEvent::Enter:
    case QEvent::MouseMove:
        m_holdsPointer = true;
        break;
    case QEvent::Leave:
    case QEvent::Hide:
        m_holdsPointer = false;
        break;
    case QEvent::NativeGesture:
        if (!m_holdsPointer)
            return true;
        break;
    default:
        break;
    }
    return SurfaceItems::eventFilter(watched, event);
}

void LayerSurface::hideWindow()
{
    m_window->setVisible(false);
    m_background->release();
    Shell::instance()->scheduleTrim();
}

void LayerSurface::setInputTransparent(bool t)
{
    if (t == m_inputTransparent)
        return;
    m_inputTransparent = t;
    if (m_window)
        m_window->setFlag(Qt::WindowTransparentForInput, t);
    Q_EMIT configChanged();
}

int LayerSurface::width() const
{
    if (m_window)
        return m_window->width();
    if ((m_anchors & AnchorLeft) && (m_anchors & AnchorRight))
        return screenSize().width() - m_margins.left() - m_margins.right();
    return m_size.width();
}

int LayerSurface::height() const
{
    if (m_window)
        return m_window->height();
    if ((m_anchors & AnchorTop) && (m_anchors & AnchorBottom))
        return screenSize().height() - m_margins.top() - m_margins.bottom();
    return m_size.height();
}

QScreen *LayerSurface::targetScreen() const
{
    return Shell::screenNamed(targetName());
}

QSize LayerSurface::screenSize() const
{
    QScreen *screen = m_screen ? m_screen.data() : targetScreen();
    if (!screen)
        screen = QGuiApplication::primaryScreen();
    return screen ? screen->geometry().size() : QSize();
}

QString LayerSurface::screenName() const
{
    QScreen *screen = m_screen ? m_screen.data() : targetScreen();
    return screen ? screen->name() : QString();
}

void LayerSurface::screensChanged()
{
    if (m_window && (!m_screen || !QGuiApplication::screens().contains(m_screen.data())))
        destroyWindow();
    sync();
    Q_EMIT outputChanged();
}

void LayerSurface::screenResized()
{
    if (!m_window) {
        contentItem()->setSize(QSizeF(width(), height()));
        Q_EMIT sizeChanged();
    }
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
    QScreen *wanted = targetScreen();
    if (m_window && !m_window->isVisible() && wanted && wanted != m_screen)
        destroyWindow();
    if (!m_window) {
        createWindow();
    } else if (!m_window->isVisible()) {
        configure();
        FrameTiming::reshown(m_window);
        m_window->setVisible(true);
        applyInput();
    }
}

void LayerSurface::createWindow()
{
    QScreen *screen = targetScreen();
    if (!screen && !targetName().isEmpty())
        return;
    m_window = new QQuickWindow;
    m_window->setObjectName(m_name);
    m_holdsPointer = false;
    m_window->installEventFilter(this);
    m_window->setColor(Qt::transparent);
    m_window->setFlags(Qt::FramelessWindowHint | Qt::WindowDoesNotAcceptFocus
                       | (m_inputTransparent ? Qt::WindowTransparentForInput : Qt::Widget));
    if (screen)
        m_window->setScreen(screen);
    m_target = screen;
    m_screen = screen ? screen : QGuiApplication::primaryScreen();
    m_window->resize(std::max(1, m_size.width()), std::max(1, m_size.height()));
    if (MARS_UI_RIG && QGuiApplication::platformName() == u"offscreen")
        m_window->resize(m_screen->size().width(),
                         m_size.height() > 0 ? m_size.height() : m_screen->size().height());
    m_layerWin = LayerShellQt::Window::get(m_window);
    configure();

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
    m_swapped = false;
    connect(
        m_window, &QQuickWindow::frameSwapped, this,
        [this] {
            if (m_swapped)
                return;
            m_swapped = true;
            QMetaObject::invokeMethod(this, &LayerSurface::firstFrame, Qt::QueuedConnection);
        },
        Qt::DirectConnection);
    connect(m_window, &QQuickWindow::frameSwapped, this, &LayerSurface::followInput,
            Qt::QueuedConnection);
    connect(m_window, &QWindow::activeChanged, this, &LayerSurface::keyboardArrived);
    connect(m_window, &QWindow::activeChanged, this,
            &LayerSurface::updateHoldsKeyboardWhileLeaving);
    FrameTiming::attach(m_window, m_name);
    FrameClock::attach(m_window);
    FramePacer::attachIf(m_window,
                         m_lowLatency ? FramePacer::Latency::Low : FramePacer::Latency::Usual);

    m_window->create();
    m_background = std::make_unique<BackgroundEffect>(m_window);
    m_window->setVisible(true);
    applyInput();
    Q_EMIT windowChanged();
    Q_EMIT sizeChanged();
}

void LayerSurface::destroyWindow()
{
    if (!m_window)
        return;
    m_window->setVisible(false);
    m_background.reset();
    contentItem()->setParentItem(nullptr);
    QQuickWindow *window = std::exchange(m_window, nullptr);
    m_layerWin = nullptr;
    m_takingKeyboard = false;
    m_keyboardReleased = false;
    m_screen = nullptr;
    m_target = nullptr;
    delete window;
    contentItem()->setSize(QSizeF(width(), height()));
    Shell::instance()->scheduleTrim();
    updateHoldsKeyboardWhileLeaving();
    Q_EMIT windowChanged();
    Q_EMIT sizeChanged();
}

void LayerSurface::configure()
{
    if (!m_layerWin)
        return;
    m_layerWin->setScope(Shell::instance()->namespacePrefix() + m_name);
    m_layerWin->setLayer(LayerShellQt::Window::Layer(m_layer));
    m_layerWin->setAnchors(LayerShellQt::Window::Anchors(m_anchors));
    m_layerWin->setMargins(m_margins);
    m_layerWin->setExclusiveZone(m_zone);
    const Keyboard asked = m_takingKeyboard ? KeyboardExclusive : m_keyboard;
    const Keyboard keyboard =
        Shell::instance()->dev() || m_keyboardReleased ? KeyboardNone : asked;
    m_layerWin->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivity(keyboard));
    m_layerWin->setActivateOnShow(false);
    m_layerWin->setCloseOnDismissed(false);
    if (m_target)
        m_layerWin->setScreen(m_target);
    else
        m_layerWin->setWantsToBeOnActiveScreen(true);
}

void LayerSurface::setInputItems(const QList<QQuickItem *> &items)
{
    m_inputItems.clear();
    for (QQuickItem *item : items)
        m_inputItems.append(item);
    applyInput();
}

std::optional<QRegion> LayerSurface::inputRegion() const
{
    if (m_inputItems.isEmpty())
        return std::nullopt;
    QRegion clickable;
    for (const auto &item : std::as_const(m_inputItems)) {
        if (!item || !item->isVisible())
            continue;
        const QRectF bounds = item->mapRectToScene(QRectF(0, 0, item->width(), item->height()));
        if (bounds.width() > 0 && bounds.height() > 0)
            clickable += QRect(int(bounds.x()), int(bounds.y()), int(bounds.width()) + 1,
                               int(bounds.height()) + 1);
    }
    return clickable.isEmpty() ? QRegion(-1, -1, 1, 1) : clickable;
}

void LayerSurface::applyInput()
{
    if (!m_window || m_inputTransparent)
        return;
    m_window->setMask(inputRegion().value_or(QRegion()));
}

void LayerSurface::followInput()
{
    if (!m_window || m_inputTransparent || m_inputItems.isEmpty() || !m_window->isVisible())
        return;
    const QRegion want = inputRegion().value_or(QRegion());
    if (want != m_window->mask())
        m_window->setMask(want);
}
