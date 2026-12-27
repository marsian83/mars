#include "coffeecup.h"

#include "onscreen.h"

#include <QLinearGradient>
#include <QPainter>
#include <QPainterPath>
#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <numbers>

namespace {

constexpr double kIconUnits = 24.0;
constexpr double kSteamRoomUnits = 7.5;

constexpr double kInsideTop = 5.0, kInsideBottom = 15.0;

constexpr std::chrono::milliseconds kSteamStep{333};
constexpr int kSteamPoses = 4;
constexpr int kWispPoints = 18;
constexpr double kWispBottom = 1.0, kWispLength = 7.5, kWispSway = 1.1, kWispBaseSway = 0.45;
constexpr std::array kWispCentres{8.6, 13.4};
constexpr double kWispStroke = 2.0;
constexpr double kWispFadedAlpha = 0.3;

QPainterPath cupOutside()
{
    QPainterPath outside(QPointF(4, 3));
    outside.lineTo(20, 3);
    outside.arcTo(QRectF(18, 3, 4, 4), 90, -90);
    outside.lineTo(22, 8);
    outside.arcTo(QRectF(18, 6, 4, 4), 0, -90);
    outside.lineTo(18, 10);
    outside.lineTo(18, 13);
    outside.arcTo(QRectF(10, 9, 8, 8), 0, -90);
    outside.lineTo(8, 17);
    outside.arcTo(QRectF(4, 9, 8, 8), 270, -90);
    outside.closeSubpath();
    return outside;
}

QPainterPath cupInside()
{
    QPainterPath inside(QPointF(6, kInsideTop));
    inside.lineTo(16, kInsideTop);
    inside.lineTo(16, 13);
    inside.arcTo(QRectF(12, 11, 4, 4), 0, -90);
    inside.lineTo(8, kInsideBottom);
    inside.arcTo(QRectF(6, 11, 4, 4), 270, -90);
    inside.closeSubpath();
    return inside;
}

QPainterPath cup()
{
    QPainterPath drawn = cupOutside();
    drawn.setFillRule(Qt::OddEvenFill);
    drawn.addRect(QRectF(18, 5, 2, 3));
    drawn.addPath(cupInside());
    drawn.addRect(QRectF(2, 19, 18, 2));
    return drawn;
}

QPainterPath wisp(double centre, double phase)
{
    QPainterPath path;
    for (int i = 0; i <= kWispPoints; ++i) {
        const double along = double(i) / kWispPoints;
        const double sway = kWispSway * (kWispBaseSway + (1 - kWispBaseSway) * along);
        const QPointF point(centre + sway * std::sin(along * 2 * std::numbers::pi - phase),
                            kWispBottom - along * kWispLength);
        if (i == 0)
            path.moveTo(point);
        else
            path.lineTo(point);
    }
    return path;
}

}

CoffeeCup::CoffeeCup(QQuickItem *parent) : QQuickPaintedItem(parent), m_screen(new OnScreen(this))
{
    m_step.setInterval(kSteamStep);
    connect(&m_step, &QTimer::timeout, this, [this] {
        m_pose = (m_pose + 1) % kSteamPoses;
        update();
    });
    connect(m_screen, &OnScreen::decoratesChanged, this, &CoffeeCup::followScreen);
    measure();
}

void CoffeeCup::measure()
{
    setImplicitWidth(m_size);
    setImplicitHeight(std::round(m_size * (1 + (m_steaming ? kSteamRoomUnits / kIconUnits : 0))));
}

void CoffeeCup::followScreen()
{
    if (m_steaming && m_screen->decorates()) {
        if (!m_step.isActive())
            m_step.start();
        return;
    }
    m_step.stop();
    const bool bent = m_pose != 0;
    m_pose = 0;
    if (bent && m_screen->shown())
        update();
}

void CoffeeCup::setColor(const QColor &c)
{
    if (c == m_color)
        return;
    m_color = c;
    Q_EMIT colorChanged();
    update();
}

void CoffeeCup::setSize(int s)
{
    if (s == m_size)
        return;
    m_size = s;
    measure();
    Q_EMIT sizeChanged();
    update();
}

void CoffeeCup::setLevel(double l)
{
    const double clamped = std::clamp(l, 0.0, 1.0);
    if (clamped == m_level)
        return;
    m_level = clamped;
    Q_EMIT levelChanged();
    update();
}

void CoffeeCup::setSteaming(bool on)
{
    if (on == m_steaming)
        return;
    m_steaming = on;
    measure();
    followScreen();
    Q_EMIT steamingChanged();
    update();
}

void CoffeeCup::paint(QPainter *p)
{
    const double scale = m_size / kIconUnits;
    p->save();
    p->setRenderHint(QPainter::Antialiasing, true);
    p->translate(std::round((width() - m_size) / 2), std::round(height() - m_size));
    p->scale(scale, scale);
    paintCup(p);
    if (m_steaming)
        paintSteam(p);
    p->restore();
}

void CoffeeCup::paintCup(QPainter *p) const
{
    const double surface = kInsideBottom - (kInsideBottom - kInsideTop) * m_level;
    QPainterPath coffee;
    coffee.addRect(QRectF(0, surface, kIconUnits, kInsideBottom - surface));
    p->fillPath(cup(), m_color);
    p->fillPath(cupInside().intersected(coffee), m_color);
}

void CoffeeCup::paintSteam(QPainter *p) const
{
    QColor faded = m_color;
    faded.setAlphaF(float(m_color.alphaF() * kWispFadedAlpha));
    QLinearGradient fade(0, kWispBottom, 0, kWispBottom - kWispLength);
    fade.setColorAt(0, m_color);
    fade.setColorAt(1, faded);
    const QPen pen(QBrush(fade), kWispStroke, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin);
    const double phase = m_pose * std::numbers::pi / 2;
    for (std::size_t i = 0; i < kWispCentres.size(); ++i)
        p->strokePath(wisp(kWispCentres[i], phase + i * std::numbers::pi), pen);
}
