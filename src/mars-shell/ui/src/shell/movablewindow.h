#pragma once

#include <QPointF>
#include <QQuickWindow>

class MovableWindow : public QQuickWindow
{
    Q_OBJECT
public:
    void setMoveBand(int height) { m_moveBand = height; }

Q_SIGNALS:
    void menuAsked(QPointF at);

protected:
    bool event(QEvent *event) override;

private:
    bool isUnclaimed(const QMouseEvent &press) const;
    bool asksForMenu(const QMouseEvent &press) const;
    bool hasDragged(const QMouseEvent &motion) const;
    bool startsMove(const QMouseEvent &motion) const;
    void takeFromItems(const QMouseEvent &motion);
    void toggleMaximized();

    int m_moveBand = 0;
    QPointF m_pressedAt;
    bool m_held = false;
    bool m_menuPressed = false;
    bool m_pressUnclaimed = false;
    bool m_earlierPressUnclaimed = false;
};
