#include "concentric.h"

#include <QQmlEngine>
#include <algorithm>

#include "pilllimit.h"
#include "roundedbox.h"

namespace {

constexpr char kSurfaceContent[] = "contentItem";

std::vector<Concentric *> &nestedItems()
{
    static std::vector<Concentric *> nested;
    return nested;
}

}

template <typename Sender, typename Signal>
void Concentric::link(const Sender *sender, Signal signal, void (Concentric::*slot)())
{
    m_links.push_back(connect(sender, signal, this, slot));
}

void Concentric::unlink()
{
    for (const QMetaObject::Connection &each : m_links)
        disconnect(each);
    m_links.clear();
}

Concentric::Concentric(QQuickItem *item)
    : QObject(item)
    , m_item(item)
{
    if (auto *box = qobject_cast<RoundedBox *>(item))
        box->followCorners(this);
}

Concentric::~Concentric() { std::erase(nestedItems(), this); }

Concentric *Concentric::qmlAttachedProperties(QObject *object)
{
    if (auto *item = qobject_cast<QQuickItem *>(object))
        return new Concentric(item);
    auto *content = object->property(kSurfaceContent).value<QQuickItem *>();
    if (!content)
        return nullptr;
    return static_cast<Concentric *>(qmlAttachedPropertiesObject<Concentric>(content));
}

void Concentric::setRadius(qreal radius)
{
    if (radius == m_radius)
        return;
    const bool wasContainer = isContainer();
    m_radius = radius;
    Q_EMIT radiusChanged();
    if (isContainer() && !wasContainer)
        adoptNestedItems();
}

void Concentric::setMinimum(qreal minimum)
{
    if (minimum == m_minimum)
        return;
    const bool wasNested = isNested();
    m_minimum = minimum;
    Q_EMIT minimumChanged();
    if (isNested() && wasNested) {
        recompute();
    } else if (isNested()) {
        nestedItems().push_back(this);
        resolve();
    } else if (wasNested) {
        unlink();
        m_container = nullptr;
        std::erase(nestedItems(), this);
    }
}

void Concentric::setDefaultRadius(qreal radius)
{
    if (radius == m_defaultRadius)
        return;
    m_defaultRadius = radius;
    Q_EMIT defaultRadiusChanged();
}

QRectF Concentric::bounds() const
{
    return m_bounds.value_or(QRectF(0, 0, m_item->width(), m_item->height()));
}

void Concentric::setBounds(const QRectF &bounds)
{
    if (m_bounds == bounds)
        return;
    m_bounds = bounds;
    Q_EMIT boundsChanged();
}

qreal Concentric::largest() const { return std::ranges::max(m_corners); }

qreal Concentric::defaultLargest() const { return std::ranges::max(m_defaultCorners); }

qreal Concentric::radiusAtDefault() const
{
    if (m_defaultRadius >= 0)
        return m_defaultRadius;
    return isNested() ? defaultLargest() : m_radius;
}

Concentric *Concentric::declaredContainer(const QQuickItem *item)
{
    auto *declared =
        static_cast<Concentric *>(qmlAttachedPropertiesObject<Concentric>(item, false));
    return declared && declared->isContainer() ? declared : nullptr;
}

std::vector<QQuickItem *> Concentric::pathToContainer()
{
    std::vector<QQuickItem *> path{m_item};
    m_container = nullptr;
    for (QQuickItem *above = m_item->parentItem(); above; above = above->parentItem()) {
        m_container = declaredContainer(above);
        if (m_container)
            break;
        path.push_back(above);
    }
    return path;
}

void Concentric::resolve()
{
    unlink();
    const std::vector<QQuickItem *> path = pathToContainer();
    for (QQuickItem *step : path)
        link(step, &QQuickItem::parentChanged, &Concentric::resolve);
    link(m_item, &QQuickItem::widthChanged, &Concentric::recompute);
    link(m_item, &QQuickItem::heightChanged, &Concentric::recompute);
    link(PillLimit::instance(), &PillLimit::changed, &Concentric::recompute);
    if (!m_item->parentItem())
        return;
    if (m_container)
        followContainer(path);
    recompute();
}

void Concentric::followContainer(const std::vector<QQuickItem *> &path)
{
    for (QQuickItem *step : path) {
        link(step, &QQuickItem::xChanged, &Concentric::recompute);
        link(step, &QQuickItem::yChanged, &Concentric::recompute);
    }
    link(m_container->m_item, &QQuickItem::widthChanged, &Concentric::recompute);
    link(m_container->m_item, &QQuickItem::heightChanged, &Concentric::recompute);
    link(m_container.data(), &Concentric::radiusChanged, &Concentric::containerRadiusChanged);
    link(m_container.data(), &Concentric::boundsChanged, &Concentric::recompute);
    link(m_container.data(), &Concentric::defaultRadiusChanged, &Concentric::recompute);
    link(m_container.data(), &Concentric::cornersChanged, &Concentric::recompute);
}

void Concentric::containerRadiusChanged()
{
    if (m_container->isContainer())
        recompute();
    else
        resolve();
}

void Concentric::adoptNestedItems()
{
    const std::vector<Concentric *> nested = nestedItems();
    for (Concentric *each : nested) {
        if (m_item->isAncestorOf(each->m_item))
            each->resolve();
    }
}

void Concentric::recompute()
{
    if (m_container && !m_container->m_item->isAncestorOf(m_item))
        return;
    const PillLimit *limit = PillLimit::instance();
    Radii corners{};
    Radii atDefault{};
    if (m_container) {
        cornersInContainer(corners, atDefault);
    } else {
        corners.fill(m_minimum);
        atDefault.fill(limit->atDefault(m_minimum));
    }
    const qreal side = std::min(m_item->width(), m_item->height());
    std::ranges::transform(corners, atDefault, corners.begin(),
                           [limit, side](qreal corner, qreal byDefault) {
                               return limit->held(corner, byDefault, side);
                           });
    if (corners == m_corners && atDefault == m_defaultCorners)
        return;
    m_corners = corners;
    m_defaultCorners = atDefault;
    Q_EMIT cornersChanged();
}

void Concentric::cornersInContainer(Radii &corners, Radii &atDefault) const
{
    const QRectF box = m_container->bounds();
    QPointF offset;
    for (const QQuickItem *step = m_item; step != m_container->m_item; step = step->parentItem())
        offset += step->position();
    const qreal left = offset.x() - box.left();
    const qreal top = offset.y() - box.top();
    const qreal right = box.right() - offset.x() - m_item->width();
    const qreal bottom = box.bottom() - offset.y() - m_item->height();
    const Radii gaps = {std::max({left, top, 0.0}), std::max({right, top, 0.0}),
                        std::max({right, bottom, 0.0}), std::max({left, bottom, 0.0})};
    const qreal minimumAtDefault = PillLimit::instance()->atDefault(m_minimum);
    const qreal outer = m_container->m_radius;
    const qreal outerAtDefault = m_container->radiusAtDefault();
    std::ranges::transform(gaps, corners.begin(),
                           [&](qreal gap) { return std::max(m_minimum, outer - gap); });
    std::ranges::transform(gaps, atDefault.begin(), [&](qreal gap) {
        return std::max(minimumAtDefault, outerAtDefault - gap);
    });
}
