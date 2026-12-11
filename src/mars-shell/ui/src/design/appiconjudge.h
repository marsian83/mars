#pragma once

#include <QColor>
#include <QImage>
#include <QRect>

namespace appicon {

inline constexpr int kJudgedSide = 256;

enum class Fit { Cover, Contain };

struct Verdict {
    Fit fit = Fit::Contain;
    QRect drawn;
    double share = 1;
};

QImage squared(const QImage &picture);

Verdict verdictOn(const QImage &icon);

Verdict loose(const QImage &icon, double share);

QColor meanColor(const QImage &icon);

QColor tileColor(const QImage &icon);

double squircleCover(double x, double y, double side);

}
