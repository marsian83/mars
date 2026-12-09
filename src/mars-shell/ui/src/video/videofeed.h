#pragma once

#include <QQuickItem>
#include <QSize>
#include <QString>
#include <QtQml/qqmlregistration.h>

#include "videostream.h"

class VideoFeed : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QString source READ source WRITE setSource NOTIFY sourceChanged)
    Q_PROPERTY(bool paused READ paused WRITE setPaused NOTIFY pausedChanged)
    Q_PROPERTY(int turn READ turn WRITE setTurn NOTIFY directionChanged)
    Q_PROPERTY(bool mirror READ mirror WRITE setMirror NOTIFY directionChanged)
    Q_PROPERTY(bool fill READ fill WRITE setFill NOTIFY shapeChanged)
    Q_PROPERTY(qreal radius READ radius WRITE setRadius NOTIFY shapeChanged)
    Q_PROPERTY(qreal split READ split WRITE setSplit NOTIFY splitChanged)
    Q_PROPERTY(QSize frameSize READ frameSize NOTIFY frameSizeChanged)
    Q_PROPERTY(bool showing READ showing NOTIFY showingChanged)
public:
    explicit VideoFeed(QQuickItem *parent = nullptr);

    QString source() const { return m_source; }
    void setSource(const QString &source);
    bool paused() const { return m_paused; }
    void setPaused(bool paused);
    int turn() const { return m_turn; }
    void setTurn(int turn);
    bool mirror() const { return m_mirror; }
    void setMirror(bool mirror);
    bool fill() const { return m_fill; }
    void setFill(bool fill);
    qreal radius() const { return m_radius; }
    void setRadius(qreal radius);
    qreal split() const { return m_split; }
    void setSplit(qreal split);
    QSize frameSize() const { return m_frameSize; }
    bool showing() const { return m_showing; }

Q_SIGNALS:
    void sourceChanged();
    void pausedChanged();
    void directionChanged();
    void shapeChanged();
    void splitChanged();
    void frameSizeChanged();
    void showingChanged();

protected:
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;
    void geometryChange(const QRectF &now, const QRectF &before) override;

private:
    void playOrStop();
    void followWindow(QQuickWindow *window);
    void frameArrived(QSize size);
    void setShowing(bool showing);
    VideoStream::Direction direction() const;
    bool stacked() const { return m_source.startsWith(VideoStream::kCameraSource); }
    qreal splitWithin(const QRectF &picture) const;

    VideoStream m_stream;
    QString m_source;
    bool m_paused = false;
    QMetaObject::Connection m_windowShown;
    int m_turn = 0;
    bool m_mirror = false;
    bool m_fill = false;
    qreal m_radius = 0;
    qreal m_split = -1;
    QSize m_frameSize;
    bool m_showing = false;
};
