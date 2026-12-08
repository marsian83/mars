#pragma once

#include <QObject>
#include <QPointF>
#include <QRectF>
#include <QSizeF>
#include <QtQml/qqmlregistration.h>

#include "mars_hypr/pinch.hpp"

class Q_DECL_HIDDEN PinchMath : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(double label READ label CONSTANT)
    Q_PROPERTY(double openAt READ openAt CONSTANT)
    Q_PROPERTY(double closeAt READ closeAt CONSTANT)
    Q_PROPERTY(int fullOpenMs READ fullOpenMs CONSTANT)
    Q_PROPERTY(int fullCloseMs READ fullCloseMs CONSTANT)
public:
    explicit PinchMath(QObject *parent = nullptr) : QObject(parent) {}

    static double label() { return mars_hypr::pinch::LABEL; }
    static double openAt() { return mars_hypr::pinch::OPEN_AT; }
    static double closeAt() { return mars_hypr::pinch::CLOSE_AT; }
    static int fullOpenMs() { return int(mars_hypr::pinch::OPEN_MS); }
    static int fullCloseMs() { return int(mars_hypr::pinch::CLOSE_MS); }

    Q_INVOKABLE static int openMs(double zoom) { return int(mars_hypr::pinch::openMs(zoom)); }
    Q_INVOKABLE static int closeMs(double zoom) { return int(mars_hypr::pinch::closeMs(zoom)); }
    Q_INVOKABLE static double stretched(double progress) { return mars_hypr::pinch::stretched(progress); }

    Q_INVOKABLE static double lens(QRectF slot, QSizeF screen, double zoom)
    {
        return cameraOf(slot, screen, zoom, 0).lens;
    }

    Q_INVOKABLE static QPointF shift(QRectF slot, QSizeF screen, double zoom, double grip)
    {
        const mars_hypr::SVec moved = cameraOf(slot, screen, zoom, grip).shift;
        return {moved.x, moved.y};
    }

private:
    static mars_hypr::pinch::SCamera cameraOf(QRectF slot, QSizeF screen, double zoom, double grip)
    {
        return mars_hypr::pinch::camera({slot.x(), slot.y(), slot.width(), slot.height()}, screen.width(), screen.height(), zoom, grip);
    }
};
