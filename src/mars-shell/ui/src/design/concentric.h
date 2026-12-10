#pragma once

#include <QMetaObject>
#include <QObject>
#include <QPointer>
#include <QQuickItem>
#include <QRectF>
#include <QtQml/qqmlregistration.h>
#include <array>
#include <cstddef>
#include <optional>
#include <vector>

class Concentric : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Concentric is an attached property")
    QML_ATTACHED(Concentric)
    Q_PROPERTY(qreal radius READ radius WRITE setRadius NOTIFY radiusChanged)
    Q_PROPERTY(qreal minimum READ minimum WRITE setMinimum NOTIFY minimumChanged)
    Q_PROPERTY(qreal defaultRadius READ defaultRadius WRITE setDefaultRadius NOTIFY defaultRadiusChanged)
    Q_PROPERTY(qreal topLeft READ topLeft NOTIFY cornersChanged)
    Q_PROPERTY(qreal topRight READ topRight NOTIFY cornersChanged)
    Q_PROPERTY(qreal bottomRight READ bottomRight NOTIFY cornersChanged)
    Q_PROPERTY(qreal bottomLeft READ bottomLeft NOTIFY cornersChanged)
    Q_PROPERTY(qreal largest READ largest NOTIFY cornersChanged)
    Q_PROPERTY(qreal defaultLargest READ defaultLargest NOTIFY cornersChanged)
public:
    enum Corner : std::size_t { TopLeft, TopRight, BottomRight, BottomLeft };
    using Radii = std::array<qreal, 4>;

    explicit Concentric(QQuickItem *item);
    ~Concentric() override;
    static Concentric *qmlAttachedProperties(QObject *object);

    qreal radius() const { return m_radius; }
    void setRadius(qreal radius);
    qreal minimum() const { return m_minimum; }
    void setMinimum(qreal minimum);
    qreal defaultRadius() const { return m_defaultRadius; }
    void setDefaultRadius(qreal radius);
    QRectF bounds() const;
    void setBounds(const QRectF &bounds);
    qreal topLeft() const { return m_corners[TopLeft]; }
    qreal topRight() const { return m_corners[TopRight]; }
    qreal bottomRight() const { return m_corners[BottomRight]; }
    qreal bottomLeft() const { return m_corners[BottomLeft]; }
    qreal largest() const;
    qreal defaultLargest() const;
    const Radii &corners() const { return m_corners; }
    bool isNested() const { return m_minimum >= 0; }

Q_SIGNALS:
    void radiusChanged();
    void minimumChanged();
    void defaultRadiusChanged();
    void boundsChanged();
    void cornersChanged();

private:
    bool isContainer() const { return m_radius >= 0; }
    qreal radiusAtDefault() const;
    static Concentric *declaredContainer(const QQuickItem *item);
    std::vector<QQuickItem *> pathToContainer();
    void resolve();
    void followContainer(const std::vector<QQuickItem *> &path);
    void containerRadiusChanged();
    void adoptNestedItems();
    void recompute();
    void cornersInContainer(Radii &corners, Radii &atDefault) const;
    void unlink();
    template <typename Sender, typename Signal>
    void link(const Sender *sender, Signal signal, void (Concentric::*slot)());

    QQuickItem *m_item;
    QPointer<Concentric> m_container;
    std::vector<QMetaObject::Connection> m_links;
    std::optional<QRectF> m_bounds;
    qreal m_radius = -1;
    qreal m_minimum = -1;
    qreal m_defaultRadius = -1;
    Radii m_corners{};
    Radii m_defaultCorners{};
};
