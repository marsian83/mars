#pragma once

#include <QColor>
#include <QQuickPaintedItem>
#include <QtQml/qqmlregistration.h>

class WindowRim : public QQuickPaintedItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QColor from MEMBER m_from WRITE setFrom NOTIFY lookChanged)
    Q_PROPERTY(QColor to MEMBER m_to WRITE setTo NOTIFY lookChanged)
    Q_PROPERTY(QColor idle MEMBER m_idle WRITE setIdle NOTIFY lookChanged)
    Q_PROPERTY(qreal lit MEMBER m_lit WRITE setLit NOTIFY lookChanged)
    Q_PROPERTY(qreal radius MEMBER m_radius WRITE setRadius NOTIFY lookChanged)
    Q_PROPERTY(qreal thickness MEMBER m_thickness WRITE setThickness NOTIFY lookChanged)
public:
    explicit WindowRim(QQuickItem *parent = nullptr);
    void paint(QPainter *painter) override;

    void setFrom(const QColor &colour);
    void setTo(const QColor &colour);
    void setIdle(const QColor &colour);
    void setLit(qreal lit);
    void setRadius(qreal radius);
    void setThickness(qreal thickness);

Q_SIGNALS:
    void lookChanged();

private:
    void changed();

    QColor m_from;
    QColor m_to;
    QColor m_idle;
    qreal m_lit = 0;
    qreal m_radius = 12;
    qreal m_thickness = 2;
};
