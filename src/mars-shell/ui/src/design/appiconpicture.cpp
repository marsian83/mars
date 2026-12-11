#include "appiconpicture.h"

#include <QByteArray>
#include <QPainter>
#include <QString>

#include <algorithm>
#include <array>
#include <cmath>
#include <vector>

using namespace Qt::StringLiterals;

namespace appicon {

namespace {

constexpr double kSmallShare = 0.8;
constexpr double kLogoShare = 0.56;
constexpr double kSmallLogoShare = 0.66;
constexpr int kTintSide = 160;
constexpr auto kBone = "#e6dacb"_L1;
constexpr auto kRust = "#e0683c"_L1;

QImage drawnOn(const QColor &ground, const QImage &icon, const Verdict &verdict, int side)
{
    QImage canvas(side, side, QImage::Format_ARGB32_Premultiplied);
    canvas.fill(ground);
    QSize size(side, side);
    if (verdict.fit == Fit::Contain) {
        const int longest = qRound(side * verdict.share);
        size = verdict.drawn.size().scaled(longest, longest, Qt::KeepAspectRatio);
        size = size.expandedTo(QSize(1, 1));
    }
    const QImage art = icon.copy(verdict.drawn)
                           .scaled(size, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
    QPainter painter(&canvas);
    painter.drawImage((side - size.width()) / 2, (side - size.height()) / 2, art);
    return canvas;
}

QImage cut(QImage opaque)
{
    const int side = opaque.width();
    for (int y = 0; y < side; ++y) {
        auto *line = reinterpret_cast<QRgb *>(opaque.scanLine(y));
        for (int x = 0; x < side; ++x) {
            const double cover = squircleCover(x + 0.5, y + 0.5, side);
            const QRgb pixel = line[x];
            line[x] = qRgba(qRound(qRed(pixel) * cover), qRound(qGreen(pixel) * cover),
                            qRound(qBlue(pixel) * cover), qRound(255 * cover));
        }
    }
    return opaque;
}

double percentile(std::vector<double> &values, double share)
{
    const auto at = values.begin() + std::ptrdiff_t(std::lround(double(values.size() - 1) * share));
    std::nth_element(values.begin(), at, values.end());
    return *at;
}

struct Pixel {
    double red = 0;
    double green = 0;
    double blue = 0;
    double cover = 0;

    double brightness() const { return 0.3 * red + 0.59 * green + 0.11 * blue; }
    double distanceTo(const Pixel &other) const
    {
        return std::hypot(red - other.red, green - other.green, blue - other.blue);
    }
};

std::vector<Pixel> pixelsOf(const QImage &art)
{
    const QImage straight = art.convertToFormat(QImage::Format_ARGB32);
    std::vector<Pixel> pixels;
    pixels.reserve(size_t(straight.width()) * straight.height());
    for (int y = 0; y < straight.height(); ++y) {
        const auto *line = reinterpret_cast<const QRgb *>(straight.constScanLine(y));
        for (int x = 0; x < straight.width(); ++x)
            pixels.push_back({qRed(line[x]) / 255.0, qGreen(line[x]) / 255.0,
                              qBlue(line[x]) / 255.0, qAlpha(line[x]) / 255.0});
    }
    return pixels;
}

struct Shade {
    double light = 0;
    double cover = 0;
};

constexpr double kMeasuredCover = 0.6;

std::vector<double> measured(const std::vector<Pixel> &pixels, auto valueOf)
{
    std::vector<double> values;
    for (const Pixel &pixel : pixels)
        if (pixel.cover > kMeasuredCover)
            values.push_back(valueOf(pixel));
    return values;
}

std::vector<Shade> containedShades(const std::vector<Pixel> &pixels)
{
    constexpr double kDarkestShare = 0.04;
    constexpr double kLightestShare = 0.96;
    constexpr double kLeastSpan = 0.25;
    constexpr double kPower = 0.8;

    std::vector<double> bright = measured(pixels, [](const Pixel &p) { return p.brightness(); });
    const double darkest = bright.empty() ? 0 : percentile(bright, kDarkestShare);
    const double lightest = bright.empty() ? 1 : percentile(bright, kLightestShare);
    const double span = std::max(lightest - darkest, kLeastSpan);
    std::vector<Shade> shades;
    shades.reserve(pixels.size());
    for (const Pixel &pixel : pixels) {
        const double stretched = std::clamp((pixel.brightness() - darkest) / span, 0.0, 1.0);
        shades.push_back({std::pow(stretched, kPower), pixel.cover});
    }
    return shades;
}

Pixel borderColor(const std::vector<Pixel> &pixels, int side)
{
    constexpr double kBandFrom = 0.025;
    constexpr double kBandPast = 0.0875;
    constexpr double kSpanFrom = 0.28;
    constexpr double kSpanPast = 0.72;

    std::vector<double> red, green, blue;
    const auto add = [&](int x, int y) {
        const Pixel &pixel = pixels[size_t(y) * side + x];
        red.push_back(pixel.red);
        green.push_back(pixel.green);
        blue.push_back(pixel.blue);
    };
    for (int depth = int(side * kBandFrom); depth < int(side * kBandPast); ++depth) {
        for (int along = int(side * kSpanFrom); along < int(side * kSpanPast); ++along) {
            add(along, depth);
            add(along, side - 1 - depth);
            add(depth, along);
            add(side - 1 - depth, along);
        }
    }
    return {percentile(red, 0.5), percentile(green, 0.5), percentile(blue, 0.5), 1};
}

std::vector<Shade> coverShades(const std::vector<Pixel> &pixels, int side)
{
    constexpr double kFarthestShare = 0.97;
    constexpr double kLeastDistance = 0.15;
    constexpr double kBackgroundPast = 0.08;
    constexpr double kFadeIn = 0.3;

    const Pixel background = borderColor(pixels, side);
    const auto distance = [&background](const Pixel &p) { return p.distanceTo(background); };
    std::vector<double> distances = measured(pixels, distance);
    const double farthest =
        std::max(distances.empty() ? 0 : percentile(distances, kFarthestShare), kLeastDistance);
    std::vector<Shade> shades;
    shades.reserve(pixels.size());
    for (const Pixel &pixel : pixels) {
        const double light = std::clamp(distance(pixel) / farthest, 0.0, 1.0);
        const double shown = std::clamp((light - kBackgroundPast) / kFadeIn, 0.0, 1.0);
        shades.push_back({light, shown * pixel.cover});
    }
    return shades;
}

}

Verdict enlarged(Verdict verdict)
{
    if (verdict.fit == Fit::Contain)
        verdict.share = std::max(verdict.share, kSmallShare);
    return verdict;
}

QImage blankTile(int side)
{
    QImage tile(side, side, QImage::Format_ARGB32_Premultiplied);
    tile.fill(Qt::black);
    return cut(tile);
}

QImage original(const QImage &icon, const Verdict &verdict, const QColor &ground, int side)
{
    return cut(drawnOn(ground, icon, verdict, side));
}

QImage inks(const QImage &icon, const Verdict &verdict, int side)
{
    return cut(drawnOn(Qt::black, icon, verdict, side));
}

QImage tintedInks(const QImage &icon, const Verdict &verdict, int side)
{
    const int worked = std::max(side, kTintSide);
    const std::vector<Pixel> pixels = pixelsOf(drawnOn(Qt::transparent, icon, verdict, worked));
    const std::vector<Shade> shades =
        verdict.fit == Fit::Cover ? coverShades(pixels, worked) : containedShades(pixels);
    QImage picture(worked, worked, QImage::Format_ARGB32_Premultiplied);
    for (int y = 0; y < worked; ++y) {
        auto *line = reinterpret_cast<QRgb *>(picture.scanLine(y));
        for (int x = 0; x < worked; ++x) {
            const Shade &shade = shades[size_t(y) * worked + x];
            const int cover = qRound(shade.cover * 255);
            const int light = qRound(shade.light * cover);
            line[x] = qRgb(light, cover - light, 0);
        }
    }
    if (worked != side)
        picture = picture.scaled(side, side, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
    return cut(picture);
}

QImage logoInks(QImage logo, int side, bool small)
{
    const Verdict verdict = loose(logo, small ? kSmallLogoShare : kLogoShare);
    if (verdict.drawn.isEmpty())
        return {};
    QPainter painter(&logo);
    painter.setCompositionMode(QPainter::CompositionMode_SourceIn);
    painter.fillRect(logo.rect(), Qt::red);
    painter.end();
    return inks(logo, verdict, side);
}

bool hasBothInks(const QByteArray &svg)
{
    const QString text = QString::fromUtf8(svg);
    return text.contains(kBone, Qt::CaseInsensitive) && text.contains(kRust, Qt::CaseInsensitive);
}

QByteArray inkedSvg(const QByteArray &svg)
{
    return QString::fromUtf8(svg)
        .replace(kBone, "#ff0000"_L1, Qt::CaseInsensitive)
        .replace(kRust, "#0000ff"_L1, Qt::CaseInsensitive)
        .toUtf8();
}

}
