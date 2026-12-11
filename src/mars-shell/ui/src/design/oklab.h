#pragma once

#include <QColor>

namespace oklab {

struct Lab {
    double lightness = 0;
    double a = 0;
    double b = 0;
};

Lab of(double red, double green, double blue);

QColor color(const Lab &lab);

QColor mix(const QColor &from, const QColor &to, double share);

double luminance(double red, double green, double blue);

double luminance(const QColor &color);

double luminance(QRgb pixel);

}
