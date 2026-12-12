#pragma once

#include <QPointer>
#include <QQuickItem>
#include <QRect>
#include <QtQml/qqmlregistration.h>

#include "surfaceitems.h"

class TipWindow : public SurfaceItems
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QRect anchorRect READ anchorRect WRITE setAnchorRect NOTIFY placementChanged)
    Q_PROPERTY(int shift READ shift WRITE setShift NOTIFY placementChanged)
    Q_PROPERTY(QQuickItem *owner READ owner WRITE setOwner NOTIFY ownerChanged)
    Q_PROPERTY(bool ownerShown READ ownerShown NOTIFY ownerShownChanged)
    Q_PROPERTY(bool shown READ shown WRITE setShown NOTIFY shownChanged)
    Q_PROPERTY(int width READ width WRITE setWidth NOTIFY sizeChanged)
    Q_PROPERTY(int height READ height WRITE setHeight NOTIFY sizeChanged)
public:
    explicit TipWindow(QObject *parent = nullptr);
    QRect anchorRect() const { return m_anchorRect; }
    int shift() const { return m_shift; }
    void setAnchorRect(const QRect &rect);
    void setShift(int shift);
    QQuickItem *owner() const { return m_owner; }
    void setOwner(QQuickItem *owner);
    bool ownerShown() const { return m_ownerShown; }
    bool shown() const { return m_shown; }
    void setShown(bool shown);
    int width() const { return m_size.width(); }
    int height() const { return m_size.height(); }
    void setWidth(int w);
    void setHeight(int h);

Q_SIGNALS:
    void placementChanged();
    void ownerChanged();
    void ownerShownChanged();
    void shownChanged();
    void sizeChanged();

private:
    void place();
    void updateOwnerShown();

    QRect m_anchorRect;
    int m_shift = 0;
    QSize m_size;
    QPointer<QQuickItem> m_owner;
    bool m_ownerShown = false;
    bool m_shown = false;
};
