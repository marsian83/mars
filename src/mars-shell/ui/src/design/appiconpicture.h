#pragma once

#include "appiconjudge.h"

namespace appicon {

Verdict enlarged(Verdict verdict);

QImage blankTile(int side);

QImage original(const QImage &icon, const Verdict &verdict, const QColor &ground, int side);

QImage inks(const QImage &icon, const Verdict &verdict, int side);

QImage tintedInks(const QImage &icon, const Verdict &verdict, int side);

QImage logoInks(QImage logo, int side, bool small);

bool hasBothInks(const QByteArray &svg);

QByteArray inkedSvg(const QByteArray &svg);

}
