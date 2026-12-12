#include "windowrim.h"

#include <QLinearGradient>
#include <QPainter>
#include <QPainterPath>
#include <QPen>
#include <QtMath>

namespace {

constexpr qreal kPower = 4;
constexpr int kCornerSteps = 14;

QColor blend(const QColor &a, const QColor &b, qreal t)
{
    return QColor::fromRgbF(float(a.redF() + (b.redF() - a.redF()) * t), float(a.greenF() + (b.greenF() - a.greenF()) * t),
                            float(a.blueF() + (b.blueF() - a.blueF()) * t), float(a.alphaF() + (b.alphaF() - a.alphaF()) * t));
}

QPainterPath squircle(const QRectF &box, qreal radius)
{
    const qreal r = std::min(radius, std::min(box.width(), box.height()) / 2);
    const QPointF centres[4] = {
        {box.right() - r, box.top() + r},
        {box.right() - r, box.bottom() - r},
        {box.left() + r, box.bottom() - r},
        {box.left() + r, box.top() + r},
    };
    const int signs[4][2] = {{1, -1}, {1, 1}, {-1, 1}, {-1, -1}};
    QPainterPath path;
    for (int corner = 0; corner < 4; ++corner) {
        for (int step = 0; step <= kCornerSteps; ++step) {
            qreal t = qreal(step) / kCornerSteps * M_PI_2;
            if (corner % 2 == 0)
                t = M_PI_2 - t;
            const qreal x = std::pow(std::cos(t), 2 / kPower) * r * signs[corner][0];
            const qreal y = std::pow(std::sin(t), 2 / kPower) * r * signs[corner][1];
            const QPointF point = centres[corner] + QPointF(x, y);
            if (corner == 0 && step == 0)
                path.moveTo(point);
            else
                path.lineTo(point);
        }
    }
    path.closeSubpath();
    return path;
}

}

WindowRim::WindowRim(QQuickItem *parent) : QQuickPaintedItem(parent)
{
    setAntialiasing(true);
    connect(this, &QQuickItem::widthChanged, this, [this] { update(); });
    connect(this, &QQuickItem::heightChanged, this, [this] { update(); });
}

void WindowRim::changed()
{
    update();
    Q_EMIT lookChanged();
}

void WindowRim::setFrom(const QColor &colour) { if (colour != m_from) { m_from = colour; changed(); } }
void WindowRim::setTo(const QColor &colour) { if (colour != m_to) { m_to = colour; changed(); } }
void WindowRim::setIdle(const QColor &colour) { if (colour != m_idle) { m_idle = colour; changed(); } }
void WindowRim::setLit(qreal lit) { if (!qFuzzyCompare(lit, m_lit)) { m_lit = lit; changed(); } }
void WindowRim::setRadius(qreal radius) { if (!qFuzzyCompare(radius, m_radius)) { m_radius = radius; changed(); } }
void WindowRim::setThickness(qreal thickness) { if (!qFuzzyCompare(thickness, m_thickness)) { m_thickness = thickness; changed(); } }

void WindowRim::paint(QPainter *painter)
{
    if (width() <= m_thickness * 2 || height() <= m_thickness * 2)
        return;
    painter->setRenderHint(QPainter::Antialiasing, true);
    const qreal half = m_thickness / 2;
    const QRectF box = QRectF(0, 0, width(), height()).adjusted(half, half, -half, -half);
    QLinearGradient sweep(box.bottomLeft(), box.topRight());
    sweep.setColorAt(0, blend(m_idle, m_from, m_lit));
    sweep.setColorAt(1, blend(m_idle, m_to, m_lit));
    painter->setPen(QPen(QBrush(sweep), m_thickness));
    painter->setBrush(Qt::NoBrush);
    painter->drawPath(squircle(box, m_radius - half));
}
