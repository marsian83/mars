#include "barfaces.h"

#include <QQuickWindow>
#include <algorithm>

#include "motion.h"
#include "springmath.h"

using namespace Qt::StringLiterals;

namespace {

constexpr double kPixelSettled = 0.5;
constexpr qreal kEdgeDrawn = 1;
constexpr qreal kEdgeNone = 0;

enum Role : int {
    ShownXRole = Qt::UserRole,
    ShownWidthRole,
    FaceYRole,
    FaceHeightRole,
    BoxXRole,
    BoxWidthRole,
    CornerRole,
    EdgeRole
};

const QHash<int, QByteArray> kRoleNames{{ShownXRole, "shownX"}, {ShownWidthRole, "shownWidth"},
                                        {FaceYRole, "faceY"},   {FaceHeightRole, "faceHeight"},
                                        {BoxXRole, "boxX"},     {BoxWidthRole, "boxWidth"},
                                        {CornerRole, "corner"}, {EdgeRole, "edge"}};

const QList<int> kFaceRoles = kRoleNames.keys();

}

BarFaces::BarFaces(QObject *owner) : QAbstractListModel(owner)
{
    motion::stiffness(Feels::glide().x(), Feels::glide().y(), m_glideK, m_glideC);
    motion::stiffness(Feels::fade().x(), Feels::fade().y(), m_fadeK, m_fadeC);
}

BarFaces::~BarFaces()
{
    if (m_clock)
        m_clock->remove(this);
}

int BarFaces::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : static_cast<int>(m_rows.size());
}

QVariant BarFaces::data(const QModelIndex &index, int role) const
{
    if (index.row() < 0 || index.row() >= rowCount())
        return {};
    const Face &face = m_rows[static_cast<std::size_t>(index.row())];
    switch (role) {
    case ShownXRole:
        return face[ShownLeft].value;
    case ShownWidthRole:
        return face[ShownRight].value - face[ShownLeft].value;
    case FaceYRole:
        return face[Top].value;
    case FaceHeightRole:
        return face[Height].value;
    case BoxXRole:
        return face[Left].value - face[ShownLeft].value;
    case BoxWidthRole:
        return face[Right].value - face[Left].value;
    case CornerRole:
        return face[Corner].value;
    case EdgeRole:
        return face[Edge].value;
    default:
        return {};
    }
}

QHash<int, QByteArray> BarFaces::roleNames() const
{
    return kRoleNames;
}

void BarFaces::setShape(const QString &shape)
{
    if (m_shape == shape)
        return;
    m_shape = shape;
    m_kind = kindOf(shape);
    Q_EMIT shapeChanged();
}

void BarFaces::setSolid(bool solid)
{
    if (m_solid == solid)
        return;
    m_solid = solid;
    aimGround(m_shapeKnown);
    Q_EMIT solidChanged();
}

void BarFaces::setGlass(qreal glass)
{
    if (m_glass == glass)
        return;
    m_glass = glass;
    aimGround(false);
    Q_EMIT glassChanged();
}

void BarFaces::setInset(qreal inset)
{
    if (m_inset == inset)
        return;
    m_inset = inset;
    Q_EMIT insetChanged();
}

void BarFaces::setCorner(qreal corner)
{
    if (m_corner == corner)
        return;
    m_corner = corner;
    Q_EMIT cornerChanged();
}

void BarFaces::place(const std::vector<QRectF> &islands, qreal width, qreal height)
{
    m_whole = wholeAim(width, height);
    m_top.target = m_kind == Kind::Floating ? m_inset : 0;
    const bool reshaped = m_kind != m_placedKind;
    m_placedKind = m_kind;
    if (!m_shapeKnown) {
        m_shapeKnown = !m_shape.isEmpty();
        snap(islands);
        return;
    }
    if (m_kind == Kind::Islands)
        placeIslands(islands, reshaped);
    else
        placeWhole(reshaped);
    aimRows();
    if (reshaped)
        setRoomAbove(std::max(m_roomAbove, m_top.target));
    if (!reshaped && !m_gliding) {
        land();
        return;
    }
    m_gliding = true;
    start();
}

bool BarFaces::advance(double dt)
{
    if (m_gliding && Motion::reduced())
        land();
    else if (m_gliding)
        glideFaces(dt);
    const double groundBefore = m_ground.value;
    const bool fading =
        motion::step(m_ground.value, m_ground.speed, m_ground.target, m_fadeK, m_fadeC, dt);
    if (m_ground.value != groundBefore)
        Q_EMIT groundChanged();
    m_running = m_gliding || fading;
    return m_running;
}

bool BarFaces::finish()
{
    land();
    if (settle(m_ground))
        Q_EMIT groundChanged();
    m_running = false;
    return true;
}

BarFaces::Kind BarFaces::kindOf(const QString &shape)
{
    if (shape == "floating"_L1)
        return Kind::Floating;
    if (shape == "islands"_L1)
        return Kind::Islands;
    return Kind::Full;
}

double BarFaces::settledWithin(std::size_t part)
{
    return part == Edge ? motion::kSettledDistance : kPixelSettled;
}

bool BarFaces::settle(Glide &glide)
{
    const bool moved = glide.value != glide.target;
    glide.value = glide.target;
    glide.speed = 0;
    return moved;
}

BarFaces::Aim BarFaces::aimAt(const QRectF &box, qreal corner, qreal edge)
{
    return {box.left(), box.right(),  box.left(), box.right(),
            box.top(),  box.height(), corner,     edge};
}

BarFaces::Aim BarFaces::valuesOf(const Face &face)
{
    Aim values{};
    for (std::size_t part = 0; part < PartCount; ++part)
        values[part] = face[part].value;
    return values;
}

BarFaces::Face BarFaces::landedAt(const Aim &aim)
{
    Face face;
    for (std::size_t part = 0; part < PartCount; ++part)
        face[part] = {aim[part], 0, aim[part]};
    return face;
}

BarFaces::Face BarFaces::cutFrom(const Face &whole, const Aim &tile)
{
    Face face = whole;
    for (const Part side : {Left, Right, ShownLeft, ShownRight})
        if (tile[side] != whole[side].value)
            face[side] = {tile[side], 0, tile[side]};
    return face;
}

BarFaces::Aim BarFaces::wholeAim(qreal width, qreal height) const
{
    if (m_kind != Kind::Floating)
        return aimAt(QRectF(0, 0, width, height), 0, kEdgeNone);
    const QRectF inset(m_inset, 0, std::max(width - 2 * m_inset, 0.0), height);
    return aimAt(inset, m_corner, kEdgeDrawn);
}

BarFaces::Aim BarFaces::tileOf(const Aim &whole, std::size_t at) const
{
    const auto onFace = [&whole](qreal x) {
        return std::clamp(x, whole[ShownLeft], whole[ShownRight]);
    };
    const qreal pastCut = whole[Height];
    Aim tile = whole;
    if (at > 0) {
        tile[ShownLeft] = onFace(m_cuts[at - 1]);
        tile[Left] = tile[ShownLeft] - pastCut;
    }
    if (at < m_cuts.size()) {
        tile[ShownRight] = onFace(m_cuts[at]);
        tile[Right] = tile[ShownRight] + pastCut;
    }
    return tile;
}

void BarFaces::cutAt(qreal x)
{
    m_cuts.push_back(m_cuts.empty() ? x : std::max(x, m_cuts.back()));
}

void BarFaces::aimIslands(const std::vector<QRectF> &islands)
{
    m_aims.clear();
    for (const QRectF &island : islands)
        m_aims.push_back(aimAt(island, island.height() / 2, kEdgeDrawn));
}

void BarFaces::aimTiles()
{
    m_aims.clear();
    for (std::size_t at = 0; at <= m_cuts.size(); ++at)
        m_aims.push_back(tileOf(m_whole, at));
}

void BarFaces::aimRows()
{
    for (std::size_t at = 0; at < m_rows.size(); ++at)
        for (std::size_t part = 0; part < PartCount; ++part)
            m_rows[at][part].target = m_aims[at][part];
}

void BarFaces::snap(const std::vector<QRectF> &islands)
{
    m_merging = false;
    m_cuts.clear();
    if (m_kind == Kind::Islands)
        aimIslands(islands);
    else
        aimTiles();
    fit(m_aims.size());
    aimRows();
    land();
}

void BarFaces::placeIslands(const std::vector<QRectF> &islands, bool reshaped)
{
    aimIslands(islands);
    if (reshaped && !m_merging && m_rows.size() == 1 && !islands.empty())
        split(islands);
    m_merging = false;
    m_cuts.clear();
    fit(m_aims.size());
}

void BarFaces::placeWhole(bool reshaped)
{
    if (reshaped) {
        m_cuts.clear();
        for (std::size_t at = 1; at < m_rows.size(); ++at)
            cutAt((m_rows[at - 1][ShownRight].value + m_rows[at][ShownLeft].value) / 2);
        m_merging = !m_cuts.empty();
    }
    aimTiles();
    fit(m_aims.size());
}

void BarFaces::split(const std::vector<QRectF> &islands)
{
    for (std::size_t at = 1; at < islands.size(); ++at)
        cutAt((islands[at - 1].right() + islands[at].left()) / 2);
    const Face whole = m_rows.front();
    const Aim now = valuesOf(whole);
    if (islands.size() > 1) {
        beginInsertRows({}, 1, static_cast<int>(islands.size()) - 1);
        for (std::size_t at = 1; at < islands.size(); ++at)
            m_rows.push_back(cutFrom(whole, tileOf(now, at)));
        endInsertRows();
    }
    m_rows.front() = cutFrom(whole, tileOf(now, 0));
    Q_EMIT dataChanged(index(0), index(0), kFaceRoles);
}

void BarFaces::fit(std::size_t count)
{
    const std::size_t before = m_rows.size();
    if (count < before) {
        beginRemoveRows({}, static_cast<int>(count), static_cast<int>(before) - 1);
        m_rows.resize(count);
        endRemoveRows();
    }
    if (count > before) {
        beginInsertRows({}, static_cast<int>(before), static_cast<int>(count) - 1);
        for (std::size_t at = before; at < count; ++at)
            m_rows.push_back(landedAt(m_aims[at]));
        endInsertRows();
    }
}

void BarFaces::glideFaces(double dt)
{
    bool moving = false;
    for (Face &face : m_rows)
        for (std::size_t part = 0; part < PartCount; ++part)
            moving |= motion::step(face[part].value, face[part].speed, face[part].target, m_glideK,
                                   m_glideC, dt, settledWithin(part));
    const double topBefore = m_top.value;
    moving |=
        motion::step(m_top.value, m_top.speed, m_top.target, m_glideK, m_glideC, dt, kPixelSettled);
    if (!m_rows.empty())
        Q_EMIT dataChanged(index(0), index(rowCount() - 1), kFaceRoles);
    if (m_top.value != topBefore)
        Q_EMIT topChanged();
    m_gliding = moving;
    if (!moving)
        arrive();
}

void BarFaces::land()
{
    for (std::size_t at = 0; at < m_rows.size(); ++at) {
        bool moved = false;
        for (Glide &glide : m_rows[at])
            moved |= settle(glide);
        if (!moved)
            continue;
        const QModelIndex row = index(static_cast<int>(at));
        Q_EMIT dataChanged(row, row, kFaceRoles);
    }
    if (settle(m_top))
        Q_EMIT topChanged();
    m_gliding = false;
    arrive();
}

void BarFaces::arrive()
{
    if (m_merging)
        collapse();
    setRoomAbove(m_top.target);
}

void BarFaces::collapse()
{
    m_merging = false;
    m_cuts.clear();
    aimTiles();
    fit(m_aims.size());
    m_rows.front() = landedAt(m_whole);
    Q_EMIT dataChanged(index(0), index(0), kFaceRoles);
}

void BarFaces::aimGround(bool fades)
{
    const bool fading = m_ground.value != m_ground.target || m_ground.speed != 0;
    m_ground.target = m_solid ? 1 : m_glass;
    if (fades || fading) {
        start();
        return;
    }
    if (settle(m_ground))
        Q_EMIT groundChanged();
}

void BarFaces::setRoomAbove(qreal roomAbove)
{
    if (m_roomAbove == roomAbove)
        return;
    m_roomAbove = roomAbove;
    Q_EMIT roomAboveChanged();
}

void BarFaces::start()
{
    if (m_running)
        return;
    QQuickWindow *window = windowOf(this);
    if (!presenting(window)) {
        finish();
        return;
    }
    if (m_clock && m_clock->parent() != window)
        m_clock->remove(this);
    m_clock = FrameClock::of(window);
    m_clock->add(this);
    m_running = true;
}
