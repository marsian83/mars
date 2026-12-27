#include "onscreen.h"

#include <QEvent>

using namespace std::chrono_literals;

namespace {
constexpr auto UNEXPOSED_HOLD = 2s;
}

OnScreen::OnScreen(QQuickItem *item) : QObject(item), m_item(item)
{
    m_unexposedHold.setSingleShot(true);
    m_unexposedHold.setInterval(UNEXPOSED_HOLD);
    connect(&m_unexposedHold, &QTimer::timeout, this, &OnScreen::holdEnded);
    connect(item, &QQuickItem::windowChanged, this, &OnScreen::follow);
    connect(item, &QQuickItem::visibleChanged, this, &OnScreen::check);
    connect(Motion::instance(), &Motion::reducedChanged, this, &OnScreen::decoratesChanged);
    follow();
}

OnScreen *OnScreen::qmlAttachedProperties(QObject *object)
{
    return new OnScreen(qobject_cast<QQuickItem *>(object));
}

bool OnScreen::eventFilter(QObject *watched, QEvent *event)
{
    if (event->type() == QEvent::Expose)
        check();
    return QObject::eventFilter(watched, event);
}

void OnScreen::follow()
{
    QQuickWindow *window = m_item->window();
    if (window != m_window) {
        if (m_window) {
            m_window->removeEventFilter(this);
            disconnect(m_window, nullptr, this, nullptr);
        }
        m_window = window;
        if (window) {
            window->installEventFilter(this);
            connect(window, &QWindow::visibleChanged, this, &OnScreen::check);
        }
    }
    check();
}

bool OnScreen::mapped() const
{
    return m_window && m_item->isVisible() && m_window->isVisible();
}

void OnScreen::check()
{
    const bool shown = mapped() && m_window->isExposed();
    if (!shown && m_shown && mapped()) {
        if (!m_unexposedHold.isActive())
            m_unexposedHold.start();
        return;
    }
    m_unexposedHold.stop();
    show(shown);
}

void OnScreen::holdEnded()
{
    show(mapped() && m_window->isExposed());
}

void OnScreen::show(bool shown)
{
    if (shown == m_shown)
        return;
    m_shown = shown;
    Q_EMIT shownChanged();
    Q_EMIT decoratesChanged();
}
