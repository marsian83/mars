#include "appiconjudge.h"

#include "oklab.h"

#include <QColor>
#include <QPainter>
#include <QTransform>

#include <algorithm>
#include <array>
#include <cmath>
#include <vector>

namespace appicon {

namespace {

constexpr double kCornerShare = 0.45;
constexpr double kCornerPower = CORNER_POWER;
constexpr int kOpaqueAlpha = 200;
constexpr int kVisibleAlpha = 40;
constexpr int kFilledAlpha = 230;
constexpr double kSquareAspect = 1.06;
constexpr double kMostEmpty = 0.002;
constexpr int kLeastZoomPercent = 100;
constexpr int kMostZoomPercent = 115;
constexpr int kFitSide = 128;
constexpr double kInsideCover = 0.5;
constexpr double kContainShare = 0.72;
constexpr double kFramedShare = 0.76;

QRect boundsOver(const QImage &icon, int alpha)
{
    int left = icon.width(), top = icon.height(), right = -1, bottom = -1;
    for (int y = 0; y < icon.height(); ++y) {
        const auto *line = reinterpret_cast<const QRgb *>(icon.constScanLine(y));
        for (int x = 0; x < icon.width(); ++x) {
            if (qAlpha(line[x]) <= alpha)
                continue;
            left = std::min(left, x);
            right = std::max(right, x);
            top = std::min(top, y);
            bottom = std::max(bottom, y);
        }
    }
    return right < 0 ? QRect() : QRect(QPoint(left, top), QPoint(right, bottom));
}

QRect squareAbout(const QRect &body, double side)
{
    const double centreX = body.x() + body.width() / 2.0;
    const double centreY = body.y() + body.height() / 2.0;
    const QPoint from(qRound(centreX - side / 2), qRound(centreY - side / 2));
    const QPoint past(qRound(centreX + side / 2), qRound(centreY + side / 2));
    return QRect(from, past - QPoint(1, 1));
}

struct FitMask {
    std::vector<uchar> inside = std::vector<uchar>(size_t(kFitSide) * kFitSide);
    int count = 0;
};

const FitMask &fitMask()
{
    static const FitMask mask = [] {
        FitMask made;
        for (int y = 0; y < kFitSide; ++y) {
            for (int x = 0; x < kFitSide; ++x) {
                const bool inside = squircleCover(x + 0.5, y + 0.5, kFitSide) >= kInsideCover;
                made.inside[size_t(y) * kFitSide + x] = inside;
                made.count += inside;
            }
        }
        return made;
    }();
    return mask;
}

bool fillsSquircle(const QImage &icon, const QRect &square)
{
    const FitMask &mask = fitMask();
    const QImage cut = icon.copy(square).scaled(kFitSide, kFitSide, Qt::IgnoreAspectRatio,
                                                Qt::SmoothTransformation);
    int empty = 0;
    for (int y = 0; y < kFitSide; ++y) {
        const auto *line = reinterpret_cast<const QRgb *>(cut.constScanLine(y));
        const uchar *inside = &mask.inside[size_t(y) * kFitSide];
        for (int x = 0; x < kFitSide; ++x)
            empty += inside[x] && qAlpha(line[x]) < kFilledAlpha;
    }
    return empty <= mask.count * kMostEmpty;
}

QRect squareFillingSquircle(const QImage &icon, const QRect &body)
{
    const int shorter = std::min(body.width(), body.height());
    const auto squareAt = [&](int zoom) { return squareAbout(body, shorter * 100.0 / zoom); };
    if (fillsSquircle(icon, squareAt(kLeastZoomPercent)))
        return squareAt(kLeastZoomPercent);
    if (!fillsSquircle(icon, squareAt(kMostZoomPercent)))
        return {};
    int tooSmall = kLeastZoomPercent;
    int enough = kMostZoomPercent;
    while (enough - tooSmall > 1) {
        const int zoom = (tooSmall + enough) / 2;
        if (fillsSquircle(icon, squareAt(zoom)))
            enough = zoom;
        else
            tooSmall = zoom;
    }
    return squareAt(enough);
}

bool roundCorners(const QImage &icon, const QRect &body)
{
    constexpr int kLeastCorner = 2;
    constexpr double kCornerPatch = 0.03;
    constexpr int kHalfAlpha = 128;
    constexpr int kCornersNeeded = 3;

    const int patch = std::max(kLeastCorner,
                               int(std::min(body.width(), body.height()) * kCornerPatch));
    const int right = body.right() + 1 - patch;
    const int bottom = body.bottom() + 1 - patch;
    int rounded = 0;
    for (const QPoint &corner : {body.topLeft(), QPoint(right, body.top()),
                                 QPoint(body.left(), bottom), QPoint(right, bottom)}) {
        int alpha = 0;
        for (int y = 0; y < patch; ++y)
            for (int x = 0; x < patch; ++x)
                alpha += qAlpha(icon.pixel(corner + QPoint(x, y)));
        rounded += alpha < kHalfAlpha * patch * patch;
    }
    return rounded >= kCornersNeeded;
}

struct Band {
    std::array<double, 3> median{};
    double spread = 0;
};

Band bandAlong(const QImage &face, const QTransform &turn, int from, int past)
{
    constexpr int kSpanFrom = 30;
    constexpr int kSpanPast = 70;

    std::array<std::vector<double>, 3> channels;
    for (int depth = from; depth < past; ++depth) {
        for (int along = kSpanFrom; along < kSpanPast; ++along) {
            const QRgb pixel = face.pixel(turn.map(QPoint(along, depth)));
            channels[0].push_back(qRed(pixel));
            channels[1].push_back(qGreen(pixel));
            channels[2].push_back(qBlue(pixel));
        }
    }
    Band band;
    for (size_t i = 0; i < channels.size(); ++i) {
        std::vector<double> &values = channels[i];
        const double count = double(values.size());
        double sum = 0;
        double squares = 0;
        for (const double value : values) {
            sum += value;
            squares += value * value;
        }
        band.spread = std::max(band.spread,
                               std::sqrt(std::max(0.0, squares / count - std::pow(sum / count, 2))));
        const auto middle = values.begin() + std::ptrdiff_t(values.size() / 2);
        std::nth_element(values.begin(), middle, values.end());
        band.median[i] = *middle;
    }
    return band;
}

bool differs(const Band &outer, const Band &inner)
{
    constexpr double kStep = 45;

    if (inner.spread >= kStep)
        return false;
    double most = 0;
    for (size_t i = 0; i < outer.median.size(); ++i)
        most = std::max(most, std::abs(outer.median[i] - inner.median[i]));
    return most > kStep;
}

bool hasFrame(const QImage &icon, const QRect &body)
{
    constexpr int kFaceSide = 100;
    constexpr int kSidesNeeded = 3;

    const QImage face = icon.copy(body)
                            .scaled(kFaceSide, kFaceSide, Qt::IgnoreAspectRatio,
                                    Qt::SmoothTransformation)
                            .convertToFormat(QImage::Format_ARGB32);
    constexpr int kLast = kFaceSide - 1;
    const std::array<QTransform, 4> sides{
        QTransform(),
        QTransform(0, 1, 1, 0, 0, 0),
        QTransform(1, 0, 0, -1, 0, kLast),
        QTransform(0, 1, -1, 0, kLast, 0),
    };
    int framed = 0;
    for (const QTransform &side : sides) {
        const Band edge = bandAlong(face, side, 1, 4);
        framed += differs(edge, bandAlong(face, side, 5, 7))
            || differs(edge, bandAlong(face, side, 10, 14));
    }
    return framed >= kSidesNeeded;
}

std::vector<uchar> inwardOf(const QImage &icon)
{
    constexpr int kOutlineAlpha = 150;
    constexpr int kOutlineWidth = 7;

    const int width = icon.width();
    const int height = icon.height();
    std::vector<uchar> solid(size_t(width) * height);
    for (int y = 0; y < height; ++y) {
        const auto *line = reinterpret_cast<const QRgb *>(icon.constScanLine(y));
        for (int x = 0; x < width; ++x)
            solid[size_t(y) * width + x] = qAlpha(line[x]) > kOutlineAlpha;
    }

    std::vector<uchar> across = solid;
    for (int y = 0; y < height; ++y) {
        const uchar *from = &solid[size_t(y) * width];
        uchar *kept = &across[size_t(y) * width];
        for (int step = -kOutlineWidth; step <= kOutlineWidth; ++step)
            for (int x = std::max(0, -step); x < std::min(width, width - step); ++x)
                kept[x] &= from[x + step];
    }

    std::vector<uchar> inward = across;
    for (int y = 0; y < height; ++y) {
        uchar *kept = &inward[size_t(y) * width];
        const int past = std::min(height, y + kOutlineWidth + 1);
        for (int near = std::max(0, y - kOutlineWidth); near < past; ++near) {
            const uchar *from = &across[size_t(near) * width];
            for (int x = 0; x < width; ++x)
                kept[x] &= from[x];
        }
    }
    return inward;
}

}

double squircleCover(double x, double y, double side)
{
    const double reach = kCornerShare * side;
    const double flat = side / 2 - reach;
    const double across = std::max(0.0, std::abs(x - side / 2) - flat) / reach;
    const double down = std::max(0.0, std::abs(y - side / 2) - flat) / reach;
    const double sum = std::pow(across, kCornerPower) + std::pow(down, kCornerPower);
    if (sum <= 0)
        return 1;
    const double norm = std::pow(sum, 1 / kCornerPower);
    const double slope = std::hypot(std::pow(across / norm, kCornerPower - 1),
                                    std::pow(down / norm, kCornerPower - 1));
    return std::clamp(0.5 - (norm - 1) * reach / slope, 0.0, 1.0);
}

QImage squared(const QImage &picture)
{
    if (picture.isNull())
        return {};
    const QImage fitted = picture.convertToFormat(QImage::Format_ARGB32_Premultiplied)
                              .scaled(kJudgedSide, kJudgedSide, Qt::KeepAspectRatio,
                                      Qt::SmoothTransformation);
    QImage icon(kJudgedSide, kJudgedSide, QImage::Format_ARGB32_Premultiplied);
    icon.fill(Qt::transparent);
    QPainter painter(&icon);
    painter.drawImage((kJudgedSide - fitted.width()) / 2, (kJudgedSide - fitted.height()) / 2,
                      fitted);
    return icon;
}

Verdict loose(const QImage &icon, double share)
{
    return {Fit::Contain, boundsOver(icon, kVisibleAlpha), share};
}

Verdict verdictOn(const QImage &icon)
{
    const QRect body = boundsOver(icon, kOpaqueAlpha);
    const Verdict contained = loose(icon, kContainShare);
    if (body.isEmpty())
        return contained;
    const int shorter = std::min(body.width(), body.height());
    if (std::max(body.width(), body.height()) > shorter * kSquareAspect)
        return contained;
    const QRect square = squareFillingSquircle(icon, body);
    if (square.isEmpty())
        return contained;
    if (roundCorners(icon, body) && hasFrame(icon, body))
        return {Fit::Contain, body, kFramedShare};
    return {Fit::Cover, square, 1};
}

QColor meanColor(const QImage &icon)
{
    QColor mean = icon.scaled(1, 1, Qt::IgnoreAspectRatio, Qt::SmoothTransformation).pixelColor(0, 0);
    mean.setAlpha(255);
    return mean;
}

QColor tileColor(const QImage &icon)
{
    constexpr std::array kLightness{.44, .40, .48, .36, .53, .32, .58, .29, .64, .70, .76, .82, .88};
    constexpr double kGreySaturation = 0.06;
    constexpr double kGreyChroma = 0.008;
    constexpr double kDarkChroma = 0.085;
    constexpr double kLightChroma = 0.06;
    constexpr double kLightFrom = 0.7;
    constexpr double kOutlineCover = 0.6;
    constexpr double kContrast = 1.9;
    constexpr double kOutlineSeen = 0.88;
    constexpr double kClearlyBetter = 0.02;
    constexpr double kGlare = 0.05;

    const QImage straight = icon.convertToFormat(QImage::Format_ARGB32);
    const std::vector<uchar> inward = inwardOf(straight);
    std::vector<double> outline;
    double red = 0, green = 0, blue = 0, saturated = 0, covered = 0;
    for (int y = 0; y < straight.height(); ++y) {
        const auto *line = reinterpret_cast<const QRgb *>(straight.constScanLine(y));
        for (int x = 0; x < straight.width(); ++x) {
            const double cover = qAlpha(line[x]) / 255.0;
            if (cover <= 0)
                continue;
            const double r = qRed(line[x]) / 255.0;
            const double g = qGreen(line[x]) / 255.0;
            const double b = qBlue(line[x]) / 255.0;
            const double weight = (std::max({r, g, b}) - std::min({r, g, b})) * cover;
            red += r * weight;
            green += g * weight;
            blue += b * weight;
            saturated += weight;
            covered += cover;
            if (cover > kOutlineCover && !inward[size_t(y) * straight.width() + x])
                outline.push_back(oklab::luminance(line[x]));
        }
    }
    const bool grey = saturated < covered * kGreySaturation;
    const double weights = std::max(saturated, 1e-6);
    const oklab::Lab own = oklab::of(red / weights, green / weights, blue / weights);
    const double hue = std::atan2(own.b, own.a);

    QColor best;
    double bestSeen = 0;
    for (const double lightness : kLightness) {
        const double chroma = grey ? kGreyChroma : lightness < kLightFrom ? kDarkChroma : kLightChroma;
        const QColor tile = oklab::color({lightness, chroma * std::cos(hue), chroma * std::sin(hue)});
        const double ground = oklab::luminance(tile);
        const auto clear = std::ranges::count_if(outline, [ground](double ink) {
            return (std::max(ink, ground) + kGlare) / (std::min(ink, ground) + kGlare) >= kContrast;
        });
        const double seen = outline.empty() ? 1 : double(clear) / double(outline.size());
        if (seen >= kOutlineSeen)
            return tile;
        if (!best.isValid() || seen > bestSeen + kClearlyBetter) {
            best = tile;
            bestSeen = seen;
        }
    }
    return best;
}

}
