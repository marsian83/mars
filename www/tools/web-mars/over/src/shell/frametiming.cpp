#include "frametiming.h"

#include <QQuickWindow>

bool FrameTiming::enabled()
{
    return false;
}

bool FrameTiming::everyFrame()
{
    return false;
}

void FrameTiming::attach(QQuickWindow *, const QString &) {}

void FrameTiming::mark(QQuickItem *, const QString &) {}

void FrameTiming::reshown(QQuickWindow *) {}
