#include "tipwindow.h"

#include <QQuickWindow>
#include <algorithm>

#include "webdesktop.h"

TipWindow::TipWindow(QObject *parent) : SurfaceItems(parent)
{
    contentItem()->setEnabled(false);
    contentItem()->setVisible(false);
}

void TipWindow::setShown(bool shown)
{
    if (shown == m_shown)
        return;
    m_shown = shown;
    if (shown) {
        contentItem()->setParentItem(WebDesktop::instance()->layer(WebDesktop::Tips));
        place();
    }
    contentItem()->setVisible(shown);
    Q_EMIT shownChanged();
}

void TipWindow::setAnchorRect(const QRect &rect)
{
    if (rect == m_anchorRect)
        return;
    m_anchorRect = rect;
    place();
    Q_EMIT placementChanged();
}

void TipWindow::setShift(int shift)
{
    if (shift == m_shift)
        return;
    m_shift = shift;
    place();
    Q_EMIT placementChanged();
}

void TipWindow::setWidth(int w)
{
    if (w == m_size.width())
        return;
    m_size.setWidth(w);
    contentItem()->setWidth(w);
    place();
    Q_EMIT sizeChanged();
}

void TipWindow::setHeight(int h)
{
    if (h == m_size.height())
        return;
    m_size.setHeight(h);
    contentItem()->setHeight(h);
    place();
    Q_EMIT sizeChanged();
}

void TipWindow::place()
{
    const QSize screen = WebDesktop::instance()->size();
    QRect anchor = m_anchorRect;
    if (m_owner && m_owner->window()) {
        const QPointF origin = m_owner->window()->contentItem()->mapFromItem(nullptr, QPointF(0, 0));
        anchor.translate(-origin.toPoint());
    }
    int x = anchor.center().x() - m_size.width() / 2 + m_shift;
    int y = anchor.bottom() + 1;
    if (y + m_size.height() > screen.height())
        y = anchor.top() - m_size.height();
    x = std::clamp(x, 0, std::max(0, screen.width() - m_size.width()));
    contentItem()->setPosition(QPointF(x, y));
}

void TipWindow::setOwner(QQuickItem *owner)
{
    if (owner == m_owner)
        return;
    if (m_owner)
        disconnect(m_owner, nullptr, this, nullptr);
    m_owner = owner;
    if (owner) {
        connect(owner, &QQuickItem::windowChanged, this, &TipWindow::updateOwnerShown);
        connect(owner, &QQuickItem::visibleChanged, this, &TipWindow::updateOwnerShown);
    }
    updateOwnerShown();
    Q_EMIT ownerChanged();
}

void TipWindow::updateOwnerShown()
{
    const bool shown = m_owner && m_owner->window() && m_owner->isVisible();
    if (shown == m_ownerShown)
        return;
    m_ownerShown = shown;
    Q_EMIT ownerShownChanged();
}
