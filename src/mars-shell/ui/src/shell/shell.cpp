#include "shell.h"

#include <QGuiApplication>
#include <QJSEngine>
#include <QKeyEvent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QScreen>
#include <QVariantMap>
#include <algorithm>
#include <chrono>
#include <cstdio>
#include <malloc.h>

#include "core/client.h"
#include "frametiming.h"
#include "keptselection.h"
#include "layersurface.h"
#include "measurementswitches.h"
#include "spring.h"

using namespace Qt::StringLiterals;

namespace {

constexpr auto kLinkedScreenPrefix = "MARSLINK-"_L1;
constexpr std::chrono::milliseconds kTrimAfterLastClose{500};

bool iconShowing(QQuickItem *item)
{
    if (!item || !item->isVisible() || !item->window() || !item->window()->isVisible())
        return false;
    const QVariant shown = item->property("iconShown");
    return !shown.isValid() || shown.toBool();
}

QRectF sceneRect(QQuickItem *item)
{
    return item->mapRectToScene(QRectF(0, 0, item->width(), item->height()));
}

}

Shell *Shell::instance()
{
    static Shell *shell = new Shell(QCoreApplication::instance());
    return shell;
}

Shell *Shell::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(instance(), QJSEngine::CppOwnership);
    return instance();
}

Shell::Shell(QObject *parent) : QObject(parent)
{
    m_trim.setSingleShot(true);
    m_trim.setInterval(kTrimAfterLastClose);
    connect(&m_trim, &QTimer::timeout, this, [] { malloc_trim(0); });
    auto *app = qGuiApp;
    connect(app, &QGuiApplication::screenAdded, this, &Shell::screensChanged);
    connect(app, &QGuiApplication::screenRemoved, this, &Shell::screensChanged,
            Qt::QueuedConnection);
    connect(app, &QCoreApplication::aboutToQuit, this, &KeptClipboard::settleBeforeQuit);
}

void Shell::configure(const Options &options)
{
    m_options = options;
    screensChanged();
}

void Shell::log(const QString &message) const
{
    std::fprintf(stderr, "mars-ui: %s\n", qPrintable(message));
}

double Shell::now() const
{
    return monotonicNow();
}

double Shell::devicePixelRatio(QQuickItem *item) const
{
    if (item && item->window())
        return item->window()->effectiveDevicePixelRatio();
    return qGuiApp->devicePixelRatio();
}

bool Shell::dresses(const QScreen *screen) const
{
    if (!m_options.output.isEmpty())
        return screen->name() == m_options.output;
    const bool headless = screen->manufacturer().isEmpty() && screen->model().isEmpty();
    const bool linkedScreen = screen->name().startsWith(kLinkedScreenPrefix);
    return dev() || !headless || linkedScreen;
}

QString Shell::focusedOutput() const
{
    const bool usable = screenNamed(m_focusedOutput) && !m_bareOutputs.contains(m_focusedOutput);
    return usable ? m_focusedOutput : QString();
}

QScreen *Shell::screenNamed(const QString &name)
{
    if (name.isEmpty())
        return nullptr;
    for (QScreen *screen : QGuiApplication::screens())
        if (screen->name() == name)
            return screen;
    return nullptr;
}

void Shell::setFocusedOutput(const QString &output)
{
    if (output == m_focusedOutput)
        return;
    m_focusedOutput = output;
    Q_EMIT focusedOutputChanged();
}

void Shell::screenResized()
{
    for (LayerSurface *surface : std::as_const(m_surfaces))
        surface->screenResized();
}

void Shell::screensChanged()
{
    for (const QScreen *screen : QGuiApplication::screens())
        connect(screen, &QScreen::geometryChanged, this, &Shell::screenResized,
                Qt::UniqueConnection);
    for (LayerSurface *surface : std::as_const(m_surfaces))
        surface->screensChanged();
    QStringList dressed, bare;
    for (const QScreen *screen : QGuiApplication::screens()) {
        if (dresses(screen))
            dressed.append(screen->name());
        else if (m_options.output.isEmpty())
            bare.append(screen->name());
    }
    if (dressed == m_outputs && bare == m_bareOutputs)
        return;
    m_outputs = dressed;
    m_bareOutputs = bare;
    Q_EMIT outputsChanged();
    scheduleTrim();
}

QStringList Shell::shownList() const
{
    QStringList names(m_shown.begin(), m_shown.end());
    names.sort();
    return names;
}

void Shell::setShown(const QString &surface, bool on)
{
    if (m_shown.contains(surface) == on)
        return;
    if (on)
        m_shown.insert(surface);
    else
        m_shown.remove(surface);
    CoreClient::instance()->setShown(shownList());
    Q_EMIT shownChanged();
}

void Shell::setBarVisible(bool visible)
{
    if (visible == m_barVisible)
        return;
    m_barVisible = visible;
    Q_EMIT barVisibleChanged();
}

void Shell::dispatch(const QString &verb, const QString &panel, const QStringList &args)
{
    Q_EMIT requested(verb, panel, args);
}

void Shell::registerIcon(const QString &output, const QString &panel, QQuickItem *item,
                         bool atEnd)
{
    m_iconsByOutput[output][panel] = {item, atEnd};
}

void Shell::setPointer(const QString &output, double x)
{
    m_pointer[output] = x;
}

QVariantMap Shell::iconSpan(const QString &output, const QString &panel) const
{
    QString barOutput = output;
    if (barOutput.isEmpty() || !m_iconsByOutput.contains(barOutput))
        barOutput = m_iconsByOutput.isEmpty() ? QString() : m_iconsByOutput.constBegin().key();
    const Icon registered = m_iconsByOutput.value(barOutput).value(panel);
    QQuickItem *item = registered.item;
    if (!iconShowing(item) || !m_barVisible)
        return {{u"end"_s, registered.atEnd}};
    const QRectF icon = sceneRect(item);
    const double pointer = m_pointer.value(barOutput, -1);
    const bool pointerOnIcon = pointer >= icon.left() && pointer <= icon.right();
    return {{u"left"_s, icon.left()},
            {u"width"_s, icon.width()},
            {u"screen"_s, item->window()->width()},
            {u"aim"_s, pointerOnIcon ? pointer : icon.center().x()},
            {u"end"_s, registered.atEnd}};
}

QString Shell::panelAt(const QString &output, double x, double y) const
{
    if (!m_barVisible || y < 0)
        return {};
    const auto icons = m_iconsByOutput.value(output);
    for (auto it = icons.begin(); it != icons.end(); ++it) {
        QQuickItem *item = it.value().item;
        if (!iconShowing(item) || y >= item->window()->height())
            continue;
        const QRectF icon = sceneRect(item);
        if (icon.left() <= x && x < icon.right())
            return it.key();
    }
    return {};
}

bool Shell::trace() const
{
    return MeasurementSwitches::get().trace;
}

bool Shell::timing() const
{
    return FrameTiming::enabled();
}

void Shell::mark(QQuickItem *item, const QString &tag) const
{
    FrameTiming::mark(item, tag);
}

int Shell::envInt(const QString &name, int fallback) const
{
    bool set = false;
    const int value = qEnvironmentVariableIntValue(name.toLatin1().constData(), &set);
    return set ? value : fallback;
}

void Shell::scheduleTrim()
{
    m_trim.start();
}

void Shell::addSurface(LayerSurface *surface)
{
    m_surfaces.insert(surface);
}

void Shell::removeSurface(LayerSurface *surface)
{
    m_surfaces.remove(surface);
}

void Shell::afterLeavingLayersReleaseKeyboard(const std::function<void()> &then)
{
    for (LayerSurface *surface : std::as_const(m_surfaces))
        surface->releaseKeyboardIfLeaving();
    if (std::ranges::none_of(m_surfaces, &LayerSurface::holdsKeyboardWhileLeaving)) {
        then();
        return;
    }
    connect(this, &Shell::leavingLayersReleasedKeyboard, this, then, Qt::SingleShotConnection);
}

void Shell::leavingLayerLostKeyboard()
{
    if (std::ranges::none_of(m_surfaces, &LayerSurface::holdsKeyboardWhileLeaving))
        Q_EMIT leavingLayersReleasedKeyboard();
}

void Shell::forwardKey(QQuickItem *target, QObject *event)
{
    if (!target || !event)
        return;
    QKeyEvent press(QEvent::KeyPress, event->property("key").toInt(),
                    Qt::KeyboardModifiers(event->property("modifiers").toInt()),
                    event->property("text").toString(),
                    event->property("isAutoRepeat").toBool());
    QCoreApplication::sendEvent(target, &press);
}
