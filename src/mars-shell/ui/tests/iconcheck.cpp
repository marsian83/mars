#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QPainter>

#include <cstdio>

#include "design/appiconjudge.h"
#include "design/appiconpicture.h"

using appicon::Fit;

namespace {

int failures = 0;

void expect(bool held, const char *what)
{
    if (!held) {
        ++failures;
        std::printf("FAIL %s\n", what);
    }
}

QImage roundedSquare(const QRectF &box, double corner, const QColor &fill)
{
    QImage icon(appicon::kJudgedSide, appicon::kJudgedSide, QImage::Format_ARGB32_Premultiplied);
    icon.fill(Qt::transparent);
    QPainter painter(&icon);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.setPen(Qt::NoPen);
    painter.setBrush(fill);
    painter.drawRoundedRect(box, corner, corner);
    return icon;
}

QImage framedSquare(double frameWidth)
{
    QImage icon = roundedSquare({20, 20, 216, 216}, 40, Qt::lightGray);
    QPainter painter(&icon);
    painter.setPen(Qt::NoPen);
    painter.setBrush(Qt::black);
    const double inset = 20 + frameWidth;
    const double side = 256 - 2 * inset;
    painter.drawRoundedRect(QRectF(inset, inset, side, side), 34, 34);
    return icon;
}

QImage circle(const QColor &fill)
{
    return roundedSquare({8, 8, 240, 240}, 120, fill);
}

}

int main(int argc, char **argv)
{
    qputenv("QT_QPA_PLATFORM", "offscreen");
    const QGuiApplication app(argc, argv);

    const QImage plain = roundedSquare({20, 20, 216, 216}, 50, Qt::darkBlue);
    const appicon::Verdict cover = appicon::verdictOn(plain);
    expect(cover.fit == Fit::Cover, "a rounded square fills the squircle");
    expect(cover.drawn.width() <= 216 && cover.drawn.width() >= 216 / 1.16,
           "a rounded square is zoomed by 1.15 at most");

    expect(appicon::verdictOn(circle(Qt::red)).fit == Fit::Contain, "a circle goes on a tile");
    expect(appicon::verdictOn(roundedSquare({20, 60, 216, 136}, 20, Qt::red)).fit == Fit::Contain,
           "a wide icon goes on a tile");
    for (const double width : {6.0, 12.0, 16.0}) {
        const appicon::Verdict framed = appicon::verdictOn(framedSquare(width));
        expect(framed.fit == Fit::Contain && framed.share > cover.share * 0.75,
               "a framed square goes on a tile, larger than a loose icon");
    }

    QImage empty(256, 256, QImage::Format_ARGB32_Premultiplied);
    empty.fill(Qt::transparent);
    expect(appicon::verdictOn(empty).drawn.isEmpty(), "an empty icon has nothing to draw");

    const QColor grey = appicon::tileColor(circle(Qt::white));
    expect(grey.saturationF() < 0.15, "a gray icon's tile is neutral");
    const QColor red = appicon::tileColor(circle(QColor(255, 120, 120)));
    expect(red.red() > red.blue() && red.red() > red.green(), "a tile keeps its icon's hue");

    for (const int side : {16, 26, 77, 154}) {
        const QImage whole = appicon::original(plain, cover, Qt::gray, side);
        expect(whole.size() == QSize(side, side), "a picture has the asked size");
        expect(qAlpha(whole.pixel(0, 0)) == 0, "the squircle cuts the corner");
        expect(qAlpha(whole.pixel(side / 2, 0)) == 255, "the squircle reaches the edge");
        const appicon::Verdict contained = appicon::verdictOn(circle(Qt::red));
        const QImage tinted = appicon::tintedInks(circle(Qt::red), contained, side);
        const auto *line = reinterpret_cast<const QRgb *>(tinted.constScanLine(side / 2));
        for (int x = 0; x < side; ++x)
            expect(qRed(line[x]) + qGreen(line[x]) + qBlue(line[x]) <= qAlpha(line[x]) + 2,
                   "inks never cover more than the tile");
    }

    for (const bool small : {false, true}) {
        constexpr int kSide = 100;
        const QImage logo = appicon::logoInks(circle(Qt::green), kSide, small);
        const QRgb middle = logo.pixel(kSide / 2, kSide / 2);
        const QRgb besideLogo = logo.pixel(10, kSide / 2);
        expect(qRed(middle) == 255 && qGreen(middle) == 0, "a logo is all light ink");
        expect(qRed(besideLogo) == 0 && qAlpha(besideLogo) == 255, "a logo sits on the tile");
    }
    expect(appicon::logoInks(empty, 100, false).isNull(), "an empty logo isn't drawn");

    constexpr int kShippedIcons = 6;
    const QDir shipped(argc > 1 ? QString::fromLocal8Bit(argv[1]) : QString());
    const QStringList icons = shipped.entryList({QStringLiteral("com.marslinux.*.svg")}, QDir::Files);
    expect(argc > 1 && icons.size() == kShippedIcons, "every icon of Mars's own is there");
    for (const QString &icon : icons) {
        QFile svg(shipped.filePath(icon));
        expect(svg.open(QIODevice::ReadOnly) && appicon::hasBothInks(svg.readAll()),
               qPrintable(icon + QStringLiteral(" is drawn in both inks")));
    }
    expect(appicon::hasBothInks("<path fill='#E6DACB'/><path fill='#E0683C'/>"),
           "the inks are found in capitals");
    expect(!appicon::hasBothInks("<path fill='#e6dacb'/>"), "one ink alone isn't ours");
    expect(appicon::inkedSvg("#E6DACB #e0683c") == "#ff0000 #0000ff", "both inks are swapped");

    std::printf("%d failures\n", failures);
    return failures == 0 ? 0 : 1;
}
