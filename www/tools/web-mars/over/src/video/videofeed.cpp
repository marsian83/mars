#include "videofeed.h"

#include <QQuickWindow>

VideoFeed::VideoFeed(QQuickItem *parent) : QQuickItem(parent) {}

void VideoFeed::setSource(const QString &source)
{
    if (source == m_source)
        return;
    m_source = source;
    Q_EMIT sourceChanged();
}

void VideoFeed::setPaused(bool paused)
{
    if (paused == m_paused)
        return;
    m_paused = paused;
    Q_EMIT pausedChanged();
}

void VideoFeed::setTurn(int turn)
{
    if (turn == m_turn)
        return;
    m_turn = turn;
    Q_EMIT directionChanged();
}

void VideoFeed::setMirror(bool mirror)
{
    if (mirror == m_mirror)
        return;
    m_mirror = mirror;
    Q_EMIT directionChanged();
}

void VideoFeed::setFill(bool fill)
{
    if (fill == m_fill)
        return;
    m_fill = fill;
    Q_EMIT shapeChanged();
}

void VideoFeed::setRadius(qreal radius)
{
    if (radius == m_radius)
        return;
    m_radius = radius;
    Q_EMIT shapeChanged();
}

void VideoFeed::setSplit(qreal split)
{
    if (split == m_split)
        return;
    m_split = split;
    Q_EMIT splitChanged();
}

QSGNode *VideoFeed::updatePaintNode(QSGNode *old, UpdatePaintNodeData *)
{
    delete old;
    return nullptr;
}

void VideoFeed::itemChange(ItemChange change, const ItemChangeData &value)
{
    QQuickItem::itemChange(change, value);
}

void VideoFeed::geometryChange(const QRectF &now, const QRectF &before)
{
    QQuickItem::geometryChange(now, before);
}

void VideoFeed::playOrStop() {}
void VideoFeed::followWindow(QQuickWindow *) {}
void VideoFeed::frameArrived(QSize) {}
void VideoFeed::setShowing(bool) {}
VideoStream::Direction VideoFeed::direction() const { return VideoStream::Direction::Upright; }
qreal VideoFeed::splitWithin(const QRectF &) const { return 0; }
