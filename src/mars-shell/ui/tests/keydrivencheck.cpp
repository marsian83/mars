#include <cstdio>

#include <QDeadlineTimer>
#include <QGuiApplication>
#include <QKeyEvent>
#include <QMouseEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QWheelEvent>

#include "design/keydriven.h"

namespace {

int wrong = 0;

void expect(const char *what, bool holds)
{
    if (holds)
        return;
    ++wrong;
    std::printf("DIFF %s\n", what);
}

void press(QQuickWindow &window, int key)
{
    QKeyEvent press(QEvent::KeyPress, key, Qt::NoModifier);
    QCoreApplication::sendEvent(&window, &press);
}

void tab(QQuickWindow &window)
{
    press(window, Qt::Key_Tab);
}

bool focusedOn(QQuickWindow &window)
{
    window.show();
    window.requestActivate();
    const QDeadlineTimer giveUp(5000);
    while (QGuiApplication::focusWindow() != &window && !giveUp.hasExpired())
        QCoreApplication::processEvents(QEventLoop::AllEvents, 50);
    return QGuiApplication::focusWindow() == &window;
}

void click(QQuickWindow &window)
{
    QMouseEvent press(QEvent::MouseButtonPress, QPointF(5, 5), QPointF(5, 5), Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
    QCoreApplication::sendEvent(&window, &press);
}

}

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    QQuickWindow window;
    QQuickWindow other;
    window.resize(100, 100);
    KeyDriven driven;
    int changes = 0;
    QObject::connect(&driven, &KeyDriven::onChanged, [&changes] { ++changes; });
    int steps = 0;
    QObject::connect(&driven, &KeyDriven::steered, [&steps] { ++steps; });

    tab(window);
    expect("nothing is watched without a window", !driven.on());
    driven.setWindow(&window);
    expect("a new window starts as the pointer's", !driven.on());
    tab(window);
    tab(window);
    expect("a key turns it on, once", driven.on() && changes == 1);
    expect("each key that steers is told", steps == 2);
    click(window);
    expect("a press turns it off", !driven.on() && changes == 2);
    press(window, Qt::Key_A);
    press(window, Qt::Key_Escape);
    expect("typing and Escape don't turn it on", !driven.on() && steps == 2);
    press(window, Qt::Key_Down);
    expect("an arrow does", driven.on());
    click(window);
    expect("the window takes focus", focusedOn(window));
    press(window, Qt::Key_Down);
    QWheelEvent wheel(QPointF(5, 5), QPointF(5, 5), {}, QPoint(0, 120), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
    QCoreApplication::sendEvent(&window, &wheel);
    expect("the wheel turns it off", !driven.on());
    QQuickItem field(window.contentItem());
    field.setFlag(QQuickItem::ItemAcceptsInputMethod);
    field.forceActiveFocus();
    expect("the field has focus", window.activeFocusItem() == &field);
    expect("focus that moves by itself is no key", steps == 4);
    press(window, Qt::Key_Return);
    expect("not from a text field", !driven.on());
    tab(window);
    expect("but Tab does, from anywhere", driven.on());

    QQuickItem first(window.contentItem());
    QQuickItem second(window.contentItem());
    first.setActiveFocusOnTab(true);
    second.setActiveFocusOnTab(true);
    first.forceActiveFocus();
    QList<std::pair<QQuickItem *, int>> tabs;
    QObject::connect(&driven, &KeyDriven::tabbed, [&](QQuickItem *from, int step) {
        expect("Tab is told once focus has moved", window.activeFocusItem() != from);
        tabs.append({from, step});
    });
    tab(window);
    press(window, Qt::Key_Backtab);
    press(window, Qt::Key_Down);
    expect("Tab and Backtab tell where they came from, an arrow doesn't", tabs == QList<std::pair<QQuickItem *, int>>{{&first, 1}, {&second, -1}});

    driven.setWindow(&other);
    expect("another window starts over", !driven.on());
    tab(window);
    expect("the window it left no longer counts", !driven.on());
    driven.setWindow(nullptr);
    tab(other);
    expect("no window, nothing watched", !driven.on());

    std::printf("%d wrong\n", wrong);
    return wrong == 0 ? 0 : 1;
}
