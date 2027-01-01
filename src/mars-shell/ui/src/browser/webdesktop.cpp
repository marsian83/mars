#include "webdesktop.h"
#include <QDebug>
#include <QParallelAnimationGroup>
#include <QPropertyAnimation>
#include <QQmlComponent>
#include <QQmlEngine>

#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QKeyEvent>
#include <QMouseEvent>
#include <QQuickWindow>
#include <QScreen>

#include <algorithm>

#include <emscripten.h>

#include "shell.h"
#include "spring.h"

namespace {

constexpr int kAnchorTop = 1, kAnchorBottom = 2, kAnchorLeft = 4, kAnchorRight = 8;
constexpr qreal kColumnShare = 0.5;
constexpr qreal kFloatWidthShare = 0.62, kFloatHeightShare = 0.7;
constexpr int kFloatCascade = 28, kFloatCascadeSteps = 6;

QEasingCurve bezier(qreal x1, qreal y1, qreal x2, qreal y2)
{
    QEasingCurve curve(QEasingCurve::BezierSpline);
    curve.addCubicBezierSegment(QPointF(x1, y1), QPointF(x2, y2), QPointF(1, 1));
    return curve;
}

const QEasingCurve kEaseOutQuint = bezier(0.23, 1, 0.32, 1);
const QEasingCurve kEaseInCubic = bezier(0.32, 0, 0.67, 0);
const QEasingCurve kAlmostLinear = bezier(0.5, 0.5, 0.75, 1);
constexpr int kWindowsMs = 379, kWindowsInMs = 410, kWindowsOutMs = 160, kFadeInMs = 173,
              kFadeOutMs = 146;
constexpr int kWorkspacesMs = 260;
constexpr qreal kPopin = 0.87, kSlideFade = 0.15;

QPropertyAnimation *animate(QObject *target, const char *property, QVariant from, QVariant to,
                            int ms, const QEasingCurve &curve, QObject *parent)
{
    auto *animation = new QPropertyAnimation(target, property, parent);
    animation->setDuration(ms);
    if (from.isValid())
        animation->setStartValue(from);
    animation->setEndValue(to);
    animation->setEasingCurve(curve);
    return animation;
}

struct Bind
{
    int key;
    bool shift;
    const char *verb;
    const char *panel;
};

constexpr Bind kBinds[] = {
    {Qt::Key_Space, false, "toggle", "launcher"},
    {Qt::Key_Escape, false, "toggle", "overview"},
    {Qt::Key_Q, false, "toggle", "notifications"},
    {Qt::Key_V, false, "toggle", "clipboard"},
};

}

WebDesktop *WebDesktop::instance()
{
    static WebDesktop *desktop = new WebDesktop(QCoreApplication::instance());
    return desktop;
}

WebDesktop::WebDesktop(QObject *parent) : QObject(parent), m_window(new QQuickWindow)
{
    m_window->setObjectName(QStringLiteral("mars-desktop"));
    m_window->setColor(Qt::black);
    m_window->setFlags(Qt::FramelessWindowHint);
    m_desk = new QQuickItem(m_window->contentItem());
    for (int i = 0; i < LayerCount; ++i) {
        m_layers[i] = new QQuickItem(i <= Top ? m_desk : m_window->contentItem());
        m_layers[i]->setZ(i);
    }
    for (int i = 1; i <= kSpaces; ++i) {
        m_spaces[i] = new QQuickItem(m_layers[Apps]);
        m_spaces[i]->setVisible(i == m_space);
    }
    m_window->installEventFilter(this);
    connect(m_window, &QQuickWindow::activeFocusItemChanged, this, &WebDesktop::focusMoved);
    connect(this, &WebDesktop::activeAppChanged, this, &WebDesktop::changed);
    FrameClock::attach(m_window);
    connect(m_window, &QWindow::widthChanged, this, &WebDesktop::resized);
    connect(m_window, &QWindow::heightChanged, this, &WebDesktop::resized);
    connect(this, &WebDesktop::usableChanged, this, [this] { relayoutAll(false); });
    m_window->showFullScreen();
    resized();
}

QSize WebDesktop::size() const
{
    return m_window->size();
}

void WebDesktop::resized()
{
    m_desk->setSize(m_window->size());
    for (QQuickItem *layer : m_layers)
        layer->setSize(m_window->size());
    for (int i = 1; i <= kSpaces; ++i)
        m_spaces[i]->setSize(m_window->size());
    Q_EMIT sizeChanged();
    Q_EMIT usableChanged();
}

QRect WebDesktop::usable() const
{
    QMargins taken;
    for (const Zone &z : m_zones) {
        if (z.zone <= 0)
            continue;
        const int a = z.anchors;
        const bool horizontal = (a & kAnchorLeft) && (a & kAnchorRight);
        const bool vertical = (a & kAnchorTop) && (a & kAnchorBottom);
        if ((a & kAnchorTop) && !(a & kAnchorBottom) &&
            (horizontal || !(a & (kAnchorLeft | kAnchorRight))))
            taken.setTop(std::max(taken.top(), z.zone));
        else if ((a & kAnchorBottom) && !(a & kAnchorTop))
            taken.setBottom(std::max(taken.bottom(), z.zone));
        else if ((a & kAnchorLeft) && !(a & kAnchorRight) && vertical)
            taken.setLeft(std::max(taken.left(), z.zone));
        else if ((a & kAnchorRight) && !(a & kAnchorLeft) && vertical)
            taken.setRight(std::max(taken.right(), z.zone));
    }
    return QRect(QPoint(0, 0), size()).marginsRemoved(taken);
}

void WebDesktop::reserve(QObject *owner, int anchors, int zone)
{
    auto it = m_zones.find(owner);
    if (it != m_zones.end() && it->anchors == anchors && it->zone == zone)
        return;
    m_zones.insert(owner, {anchors, zone});
    Q_EMIT usableChanged();
}

void WebDesktop::release(QObject *owner)
{
    if (m_zones.remove(owner))
        Q_EMIT usableChanged();
}

void WebDesktop::addApp(QQuickItem *frame, QObject *app)
{
    m_apps.append(frame);
    if (!frame->property("_webId").isValid()) {
        frame->setProperty("_webId", m_nextWindow++);
        frame->setProperty("_webName", app ? app->property("name") : QVariant());
    }
    raiseApp(frame);
    if (!frame->property("_webDecor").value<QObject *>()) {
        if (QQmlEngine *engine = qmlEngine(app)) {
            QQmlComponent component(engine, QStringLiteral("Mars"),
                                    QStringLiteral("WebWindowDecor"));
            QObject *decor = component.createWithInitialProperties(
                {{QStringLiteral("frame"), QVariant::fromValue(frame)},
                 {QStringLiteral("backdrop"), QVariant::fromValue(m_layers[Background])}});
            if (decor) {
                decor->setParent(frame);
                frame->setProperty("_webDecor", QVariant::fromValue(decor));
            } else {
                qWarning() << component.errorString();
            }
        }
    }
    if (!floats(frame)) {
        const int space = spaceOf(frame);
        tile(frame, space);
        if (m_layout == Layout::Floating) {
            placeFloating(frame);
        } else {
            scrollIntoView(frame);
            relayout(space, true, frame);
        }
    }
    changed();
    frame->setTransformOrigin(QQuickItem::Center);
    animate(frame, "opacity", 0.0, 1.0, kFadeInMs, kAlmostLinear, frame)
        ->start(QAbstractAnimation::DeleteWhenStopped);
    animate(frame, "scale", kPopin, 1.0, kWindowsInMs, kEaseOutQuint, frame)
        ->start(QAbstractAnimation::DeleteWhenStopped);
}

bool WebDesktop::floats(const QQuickItem *frame)
{
    return frame->property("_webName").toString() == QStringLiteral("settings");
}

bool WebDesktop::floating(const QQuickItem *frame) const
{
    return floats(frame) || m_layout == Layout::Floating;
}

void WebDesktop::placeFloating(QQuickItem *frame)
{
    const QRectF area = usable();
    const QSizeF size(area.width() * kFloatWidthShare, area.height() * kFloatHeightShare);
    const qreal step = kFloatCascade * (m_floatsPlaced++ % kFloatCascadeSteps);
    const QPointF at(area.x() + (area.width() - size.width()) / 2 + step,
                     area.y() + (area.height() - size.height()) / 2 + step);
    moveTo(frame, QRectF(at, size), false);
}

void WebDesktop::leavesOf(Tile *tile, QList<Tile *> &leaves)
{
    if (!tile)
        return;
    if (!tile->a) {
        leaves << tile;
        return;
    }
    leavesOf(tile->a, leaves);
    leavesOf(tile->b, leaves);
}

qreal WebDesktop::columnWidth(int count) const
{
    const qreal whole = usable().width();
    return count > 1 ? whole * kColumnShare : whole;
}

void WebDesktop::scrollIntoView(QQuickItem *frame)
{
    const int space = spaceOf(frame);
    if (m_layout != Layout::Scrolling || !space)
        return;
    QList<Tile *> leaves;
    leavesOf(m_tiles[space], leaves);
    int index = -1;
    for (int i = 0; i < leaves.size(); ++i)
        if (leaves[i]->frame == frame)
            index = i;
    if (index < 0)
        return;
    const QRectF area = usable();
    const qreal column = columnWidth(leaves.size());
    const qreal left = area.x() + m_strip[space] + index * column;
    if (left < area.x())
        m_strip[space] += area.x() - left;
    else if (left + column > area.x() + area.width())
        m_strip[space] -= left + column - area.x() - area.width();
}

void WebDesktop::scrollStrip(qreal shift)
{
    if (m_layout != Layout::Scrolling)
        return;
    m_strip[m_space] += shift;
    relayout(m_space, true);
}

void WebDesktop::setLayout(const QString &name)
{
    const Layout next = name == QStringLiteral("scrolling")  ? Layout::Scrolling
                        : name == QStringLiteral("floating") ? Layout::Floating
                                                             : Layout::Tiling;
    if (next == m_layout)
        return;
    m_layout = next;
    for (qreal &shift : m_strip)
        shift = 0;
    if (m_layout == Layout::Floating) {
        changed();
        return;
    }
    if (m_active)
        scrollIntoView(m_active);
    relayoutAll(true);
}

void WebDesktop::changed()
{
    if (m_changePending)
        return;
    m_changePending = true;
    QMetaObject::invokeMethod(
        this,
        [this] {
            m_changePending = false;
            EM_ASM({ globalThis.marsDesktopChanged &&globalThis.marsDesktopChanged(); });
        },
        Qt::QueuedConnection);
}

WebDesktop::Tile *WebDesktop::leafOf(Tile *tile, const QQuickItem *frame)
{
    if (!tile)
        return nullptr;
    if (!tile->a)
        return tile->frame == frame ? tile : nullptr;
    if (Tile *found = leafOf(tile->a, frame))
        return found;
    return leafOf(tile->b, frame);
}

WebDesktop::Tile *WebDesktop::lastLeaf(Tile *tile)
{
    while (tile && tile->b)
        tile = tile->b;
    return tile;
}

void WebDesktop::split(Tile *tile, const QRectF &box)
{
    tile->box = box;
    if (!tile->a)
        return;
    if (tile->sideBySide) {
        const qreal half = box.width() / 2;
        split(tile->a, QRectF(box.x(), box.y(), half, box.height()));
        split(tile->b, QRectF(box.x() + half, box.y(), box.width() - half, box.height()));
    } else {
        const qreal half = box.height() / 2;
        split(tile->a, QRectF(box.x(), box.y(), box.width(), half));
        split(tile->b, QRectF(box.x(), box.y() + half, box.width(), box.height() - half));
    }
}

void WebDesktop::tile(QQuickItem *frame, int space)
{
    if (space < 1 || space > kSpaces || leafOf(m_tiles[space], frame))
        return;
    auto *leaf = new Tile;
    leaf->frame = frame;
    if (!m_tiles[space]) {
        m_tiles[space] = leaf;
        return;
    }
    split(m_tiles[space], usable());
    Tile *target = nullptr;
    for (auto it = m_apps.crbegin(); it != m_apps.crend() && !target; ++it)
        if (*it && *it != frame)
            target = leafOf(m_tiles[space], *it);
    if (!target)
        target = lastLeaf(m_tiles[space]);
    auto *kept = new Tile;
    kept->frame = target->frame;
    kept->parent = target;
    leaf->parent = target;
    target->frame = nullptr;
    target->sideBySide = target->box.width() > target->box.height();
    target->a = kept;
    target->b = leaf;
}

int WebDesktop::untile(QQuickItem *frame)
{
    for (int space = 1; space <= kSpaces; ++space) {
        Tile *leaf = leafOf(m_tiles[space], frame);
        if (!leaf)
            continue;
        Tile *parent = leaf->parent;
        if (!parent) {
            delete leaf;
            m_tiles[space] = nullptr;
            return space;
        }
        Tile *sibling = parent->a == leaf ? parent->b : parent->a;
        parent->frame = sibling->frame;
        parent->a = sibling->a;
        parent->b = sibling->b;
        parent->sideBySide = sibling->sideBySide;
        if (parent->a)
            parent->a->parent = parent;
        if (parent->b)
            parent->b->parent = parent;
        delete leaf;
        delete sibling;
        return space;
    }
    return 0;
}

QRectF WebDesktop::placed(const QRectF &box) const
{
    const QRectF area = usable();
    const qreal edge = 0.5;
    const qreal left = box.left() <= area.left() + edge ? m_gapsOut : m_gapsIn;
    const qreal top = box.top() <= area.top() + edge ? m_gapsOut : m_gapsIn;
    const qreal right = box.right() >= area.right() - edge ? m_gapsOut : m_gapsIn;
    const qreal bottom = box.bottom() >= area.bottom() - edge ? m_gapsOut : m_gapsIn;
    return box.adjusted(left, top, -right, -bottom);
}

void WebDesktop::relayout(int space, bool animate, QQuickItem *arriving)
{
    Tile *root = space >= 1 && space <= kSpaces ? m_tiles[space] : nullptr;
    if (!root || m_layout == Layout::Floating) {
        changed();
        return;
    }
    const QRectF area = usable();
    split(root, area);
    QList<Tile *> leaves;
    leavesOf(root, leaves);
    const qreal column = columnWidth(leaves.size());
    if (m_layout == Layout::Scrolling) {
        const qreal overflow = std::max<qreal>(0, column * leaves.size() - area.width());
        m_strip[space] = std::clamp<qreal>(m_strip[space], -overflow, 0);
    }
    const bool shown = m_spaces[space]->isVisible();
    for (int i = 0; i < leaves.size(); ++i) {
        QQuickItem *frame = leaves[i]->frame;
        if (!frame || frame == m_dragging)
            continue;
        const QRectF box =
            m_layout == Layout::Scrolling
                ? QRectF(area.x() + m_strip[space] + i * column, area.y(), column, area.height())
                : leaves[i]->box;
        moveTo(frame, placed(box), animate && frame != arriving && frame->isVisible() && shown);
    }
    changed();
}

void WebDesktop::moveTo(QQuickItem *frame, const QRectF &to, bool animate)
{
    frame->setProperty("_webTarget", to);
    for (QParallelAnimationGroup *running : frame->findChildren<QParallelAnimationGroup *>(
             QStringLiteral("_tileMove"), Qt::FindDirectChildrenOnly))
        running->stop();
    if (!animate) {
        frame->setPosition(to.topLeft());
        frame->setSize(to.size());
        return;
    }
    auto *group = new QParallelAnimationGroup(frame);
    group->setObjectName(QStringLiteral("_tileMove"));
    group->addAnimation(
        ::animate(frame, "x", frame->x(), to.x(), kWindowsMs, kEaseOutQuint, group));
    group->addAnimation(
        ::animate(frame, "y", frame->y(), to.y(), kWindowsMs, kEaseOutQuint, group));
    group->addAnimation(
        ::animate(frame, "width", frame->width(), to.width(), kWindowsMs, kEaseOutQuint, group));
    group->addAnimation(
        ::animate(frame, "height", frame->height(), to.height(), kWindowsMs, kEaseOutQuint, group));
    group->start(QAbstractAnimation::DeleteWhenStopped);
}

void WebDesktop::relayoutAll(bool animate)
{
    for (int space = 1; space <= kSpaces; ++space)
        relayout(space, animate);
}

void WebDesktop::setGaps(int inner, int outer)
{
    if (inner == m_gapsIn && outer == m_gapsOut)
        return;
    m_gapsIn = inner;
    m_gapsOut = outer;
    relayoutAll(true);
}

void WebDesktop::dropDragged(QPointF at)
{
    QQuickItem *dragged = m_dragging;
    m_dragging = nullptr;
    const int space = spaceOf(dragged);
    Tile *from = leafOf(m_tiles[space], dragged);
    if (!from)
        return;
    QList<Tile *> leaves{m_tiles[space]};
    Tile *onto = nullptr;
    for (int i = 0; i < leaves.size(); ++i) {
        if (leaves[i]->a)
            leaves << leaves[i]->a << leaves[i]->b;
        else if (leaves[i] != from && leaves[i]->box.contains(at))
            onto = leaves[i];
    }
    if (onto)
        std::swap(from->frame, onto->frame);
    relayout(space, true);
}

void WebDesktop::requestClose(QQuickItem *frame)
{
    if (!frame || frame->property("_closing").toBool())
        return;
    frame->setProperty("_closing", true);
    auto *group = new QParallelAnimationGroup(frame);
    group->addAnimation(
        animate(frame, "opacity", QVariant(), 0.0, kFadeOutMs, kAlmostLinear, group));
    group->addAnimation(
        animate(frame, "scale", QVariant(), kPopin, kWindowsOutMs, kEaseInCubic, group));
    QPointer<QQuickItem> guard(frame);
    connect(group, &QAbstractAnimation::finished, this, [this, guard] {
        if (!guard)
            return;
        guard->setProperty("_closing", false);
        Q_EMIT closeAppRequested(guard);
    });
    group->start(QAbstractAnimation::DeleteWhenStopped);
}

void WebDesktop::stopSliding()
{
    for (int i = 1; i <= kSpaces; ++i) {
        const auto running =
            m_spaces[i]->findChildren<QPropertyAnimation *>(Qt::FindDirectChildrenOnly);
        for (QPropertyAnimation *animation : running)
            animation->stop();
        m_spaces[i]->setOpacity(1);
    }
}

void WebDesktop::followSwipe(qreal shift)
{
    stopSliding();
    const qreal width = m_window->width();
    const int direction = shift > 0 ? 1 : -1;
    const int next = m_space + direction;
    const bool exists = shift != 0 && next >= 1 && next <= kSpaces;
    const qreal moved = exists ? shift : shift * 0.18;
    for (int i = 1; i <= kSpaces; ++i) {
        QQuickItem *space = m_spaces[i];
        if (i == m_space) {
            space->setVisible(true);
            space->setX(-moved * width);
        } else if (exists && i == next) {
            space->setVisible(true);
            space->setX((direction - moved) * width);
        } else {
            space->setVisible(false);
            space->setX(0);
        }
    }
}

void WebDesktop::setWorkspace(int number)
{
    if (number < 1 || number > kSpaces)
        return;
    stopSliding();
    const qreal width = m_window->width();
    auto slide = [](QQuickItem *space, qreal from, qreal to, bool hideAfter) {
        auto *move = new QPropertyAnimation(space, "x", space);
        move->setDuration(460);
        move->setStartValue(from);
        move->setEndValue(to);
        move->setEasingCurve(QEasingCurve::OutQuint);
        if (hideAfter)
            QObject::connect(move, &QAbstractAnimation::finished, space, [space] {
                space->setVisible(false);
                space->setX(0);
            });
        move->start(QAbstractAnimation::DeleteWhenStopped);
    };
    if (number == m_space) {
        for (int i = 1; i <= kSpaces; ++i) {
            QQuickItem *space = m_spaces[i];
            if (!space->isVisible() || space->x() == 0)
                continue;
            if (i == m_space)
                slide(space, space->x(), 0, false);
            else
                slide(space, space->x(), i > m_space ? width : -width, true);
        }
        return;
    }
    const int direction = number > m_space ? 1 : -1;
    QQuickItem *leaving = m_spaces[m_space];
    QQuickItem *arriving = m_spaces[number];
    m_space = number;
    for (int i = 1; i <= kSpaces; ++i)
        if (m_spaces[i] != leaving && m_spaces[i] != arriving && m_spaces[i]->isVisible()) {
            m_spaces[i]->setVisible(false);
            m_spaces[i]->setX(0);
        }
    if (arriving->isVisible()) {
        slide(leaving, leaving->x(), -direction * width, true);
        slide(arriving, arriving->x(), 0, false);
    } else {
        const qreal shift = kSlideFade * width;
        arriving->setVisible(true);
        animate(leaving, "x", leaving->x(), -direction * shift, kWorkspacesMs, kEaseOutQuint,
                leaving)
            ->start(QAbstractAnimation::DeleteWhenStopped);
        auto *out = animate(leaving, "opacity", leaving->opacity(), 0.0, kWorkspacesMs,
                            kEaseOutQuint, leaving);
        QObject::connect(out, &QAbstractAnimation::finished, leaving, [leaving] {
            leaving->setVisible(false);
            leaving->setX(0);
            leaving->setOpacity(1);
        });
        out->start(QAbstractAnimation::DeleteWhenStopped);
        animate(arriving, "x", direction * shift, 0.0, kWorkspacesMs, kEaseOutQuint, arriving)
            ->start(QAbstractAnimation::DeleteWhenStopped);
        animate(arriving, "opacity", 0.0, 1.0, kWorkspacesMs, kEaseOutQuint, arriving)
            ->start(QAbstractAnimation::DeleteWhenStopped);
    }
    activateTopOfShownWorkspace();
}

void WebDesktop::activateTopOfShownWorkspace()
{
    m_active = nullptr;
    for (const QPointer<QQuickItem> &frame : m_apps)
        if (frame && frame->parentItem() == m_spaces[m_space])
            m_active = frame;
    if (m_active)
        m_active->forceActiveFocus();
    Q_EMIT activeAppChanged();
}

void WebDesktop::removeApp(QQuickItem *frame)
{
    relayout(untile(frame), true);
    m_apps.removeAll(frame);
    m_apps.removeAll(nullptr);
    if (m_active == frame) {
        activateTopOfShownWorkspace();
    }
}

void WebDesktop::raiseApp(QQuickItem *frame)
{
    m_apps.removeAll(frame);
    m_apps.append(frame);
    for (int i = 0; i < m_apps.size(); ++i)
        if (m_apps[i])
            m_apps[i]->setZ(i);
    if (m_active != frame) {
        m_active = frame;
        Q_EMIT activeAppChanged();
        if (m_layout == Layout::Scrolling && leafOf(m_tiles[spaceOf(frame)], frame)) {
            scrollIntoView(frame);
            relayout(spaceOf(frame), true);
        }
    }
    frame->forceActiveFocus();
}

void WebDesktop::pressAt(QPointF scene)
{
    QQuickItem *host = appHost();
    if (!host)
        return;
    QQuickItem *frame = appAt(host->mapFromScene(scene));
    if (frame)
        Q_EMIT appPressed(frame, frame->mapFromScene(scene));
}

QQuickItem *WebDesktop::appAt(QPointF at) const
{
    for (auto it = m_apps.crbegin(); it != m_apps.crend(); ++it) {
        QQuickItem *frame = *it;
        if (frame && frame->isVisible() && frame->parentItem() == appHost() &&
            QRectF(frame->position(), frame->size()).contains(at))
            return frame;
    }
    return nullptr;
}

bool WebDesktop::altBinding(int key, Qt::KeyboardModifiers modifiers)
{
    if (!(modifiers & Qt::AltModifier))
        return false;
    const bool shift = modifiers & Qt::ShiftModifier;
    if (key == Qt::Key_Space && shift) {
        Shell::instance()->setBarVisible(!Shell::instance()->barVisible());
        return true;
    }
    if (key == Qt::Key_Return || key == Qt::Key_Enter) {
        Q_EMIT openRequested(QStringLiteral("terminal"));
        return true;
    }
    if (key == Qt::Key_W) {
        if (m_active)
            requestClose(m_active);
        return true;
    }
    if (key == Qt::Key_Delete && (modifiers & Qt::ControlModifier)) {
        Shell::instance()->dispatch(QStringLiteral("toggle"), QStringLiteral("session"));
        return true;
    }
    for (const Bind &bind : kBinds) {
        if (bind.key == key && bind.shift == shift) {
            Shell::instance()->dispatch(QString::fromLatin1(bind.verb),
                                        QString::fromLatin1(bind.panel));
            return true;
        }
    }
    return false;
}

bool WebDesktop::eventFilter(QObject *watched, QEvent *event)
{
    if (watched != m_window)
        return QObject::eventFilter(watched, event);
    switch (event->type()) {
    case QEvent::Close:
        event->ignore();
        return true;
    case QEvent::KeyPress: {
        auto *key = static_cast<QKeyEvent *>(event);
        if (!key->isAutoRepeat() && altBinding(key->key(), key->modifiers()))
            return true;
        break;
    }
    case QEvent::MouseButtonPress: {
        auto *mouse = static_cast<QMouseEvent *>(event);
        QQuickItem *frame = appAt(mouse->scenePosition());
        if (frame && frame != m_active)
            raiseApp(frame);
        if (frame && mouse->button() == Qt::LeftButton && (mouse->modifiers() & Qt::AltModifier)) {
            m_dragging = frame;
            for (QParallelAnimationGroup *running : frame->findChildren<QParallelAnimationGroup *>(
                     QStringLiteral("_tileMove"), Qt::FindDirectChildrenOnly))
                running->stop();
            m_dragFrom = mouse->scenePosition();
            m_frameFrom = frame->position();
            return true;
        }
        break;
    }
    case QEvent::MouseMove:
        if (m_dragging) {
            auto *mouse = static_cast<QMouseEvent *>(event);
            m_dragging->setPosition(m_frameFrom + mouse->scenePosition() - m_dragFrom);
            return true;
        }
        break;
    case QEvent::MouseButtonRelease:
        if (m_dragging) {
            if (floating(m_dragging)) {
                m_dragging->setProperty("_webTarget",
                                        QRectF(m_dragging->position(), m_dragging->size()));
                m_dragging = nullptr;
                changed();
            } else {
                dropDragged(static_cast<QMouseEvent *>(event)->scenePosition());
            }
            return true;
        }
        break;
    default:
        break;
    }
    return QObject::eventFilter(watched, event);
}

void WebDesktop::focusMoved()
{
    QQuickItem *item = m_window->activeFocusItem();
    if (!item || item == m_window->contentItem()) {
        QMetaObject::invokeMethod(
            this,
            [this] {
                QQuickItem *now = m_window->activeFocusItem();
                if ((!now || now == m_window->contentItem()) && m_active && m_active->isVisible())
                    m_active->forceActiveFocus();
            },
            Qt::QueuedConnection);
        return;
    }
    for (QQuickItem *at = item; at; at = at->parentItem()) {
        QQuickItem *parent = at->parentItem();
        bool onLayer = false;
        for (QQuickItem *layerItem : m_layers)
            onLayer = onLayer || parent == layerItem;
        if (!onLayer)
            continue;
        const QVariant keys = at->property("marsKeys");
        if (keys.isValid() && !keys.toBool() && m_lastFocus && m_lastFocus != item &&
            m_lastFocus->window() == m_window && m_lastFocus->isVisible()) {
            QPointer<QQuickItem> back = m_lastFocus;
            QMetaObject::invokeMethod(
                this,
                [back] {
                    if (back)
                        back->forceActiveFocus();
                },
                Qt::QueuedConnection);
            return;
        }
        break;
    }
    if (item && item != m_window->contentItem())
        m_lastFocus = item;
}

int WebDesktop::spaceOf(const QQuickItem *frame) const
{
    for (int i = 1; i <= kSpaces; ++i)
        if (frame && frame->parentItem() == m_spaces[i])
            return i;
    return 0;
}

QQuickItem *WebDesktop::frameOf(const QString &key) const
{
    for (const QPointer<QQuickItem> &frame : m_apps) {
        if (!frame)
            continue;
        const QString id = QString::number(frame->property("_webId").toInt());
        if (key == QStringLiteral("w") + id || key == QStringLiteral("0x") + id)
            return frame;
    }
    return nullptr;
}

QString WebDesktop::windowsJson() const
{
    static const QHash<QString, QString> titles = {
        {QStringLiteral("terminal"), QStringLiteral("zsh")},
        {QStringLiteral("settings"), QStringLiteral("Settings")},
        {QStringLiteral("store"), QStringLiteral("Store")},
        {QStringLiteral("files"), QStringLiteral("Files")},
        {QStringLiteral("properties"), QStringLiteral("Properties")},
    };
    QJsonArray windows;
    for (int rank = m_apps.size() - 1; rank >= 0; --rank) {
        QQuickItem *frame = m_apps[rank];
        if (!frame)
            continue;
        const QString id = QString::number(frame->property("_webId").toInt());
        const QString name = frame->property("_webName").toString().section(u'-', 0, 0);
        const QVariant target = frame->property("_webTarget");
        const QRectF box = target.isValid() && frame != m_dragging
                               ? target.toRectF()
                               : QRectF(frame->position(), frame->size());
        windows.append(QJsonObject{
            {QStringLiteral("address"), QStringLiteral("0x") + id},
            {QStringLiteral("stable_id"), QStringLiteral("w") + id},
            {QStringLiteral("title"), titles.value(name, name)},
            {QStringLiteral("class"), name},
            {QStringLiteral("ws"), spaceOf(frame)},
            {QStringLiteral("x"), box.x()},
            {QStringLiteral("y"), box.y()},
            {QStringLiteral("w"), box.width()},
            {QStringLiteral("h"), box.height()},
            {QStringLiteral("focused"), frame == m_active.data()},
            {QStringLiteral("floating"), floating(frame)},
        });
    }
    static const char *const layouts[] = {"tiling", "scrolling", "floating"};
    const QRect area = usable();
    const QSize whole = size();
    QScreen *screen = QGuiApplication::primaryScreen();
    return QString::fromUtf8(
        QJsonDocument(QJsonObject{
                          {QStringLiteral("width"), whole.width()},
                          {QStringLiteral("height"), whole.height()},
                          {QStringLiteral("reserved"),
                           QJsonArray{area.left(), area.top(), whole.width() - area.right() - 1,
                                      whole.height() - area.bottom() - 1}},
                          {QStringLiteral("space"), m_space},
                          {QStringLiteral("screen"), screen ? screen->name() : QString()},
                          {QStringLiteral("layout"),
                           QString::fromLatin1(layouts[static_cast<int>(m_layout)])},
                          {QStringLiteral("windows"), windows},
                      })
            .toJson(QJsonDocument::Compact));
}

void WebDesktop::focusWindow(const QString &address)
{
    QQuickItem *frame = frameOf(address);
    if (!frame)
        return;
    const int number = spaceOf(frame);
    if (number && number != m_space)
        setWorkspace(number);
    raiseApp(frame);
}

void WebDesktop::moveWindow(const QString &address, int number)
{
    QQuickItem *frame = frameOf(address);
    if (!frame || number < 1 || number > kSpaces || spaceOf(frame) == number)
        return;
    const int from = untile(frame);
    frame->setParentItem(m_spaces[number]);
    if (!floats(frame)) {
        tile(frame, number);
        relayout(number, false);
    }
    relayout(from, false);
    if (m_active == frame && number != m_space) {
        activateTopOfShownWorkspace();
    }
}
