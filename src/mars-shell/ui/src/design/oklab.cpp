#include "oklab.h"

#include <algorithm>
#include <array>
#include <cmath>

namespace oklab {

namespace {

double linear(double channel)
{
    return channel <= 0.04045 ? channel / 12.92 : std::pow((channel + 0.055) / 1.055, 2.4);
}

double encoded(double channel)
{
    const double inGamut = std::clamp(channel, 0.0, 1.0);
    return inGamut <= 0.0031308 ? 12.92 * inGamut : 1.055 * std::pow(inGamut, 1 / 2.4) - 0.055;
}

double cubed(double value)
{
    return value * value * value;
}

}

Lab of(double red, double green, double blue)
{
    const double r = linear(red);
    const double g = linear(green);
    const double b = linear(blue);
    const double l = std::cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    const double m = std::cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    const double s = std::cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    return {0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s};
}

QColor color(const Lab &lab)
{
    const double l = cubed(lab.lightness + 0.3963377774 * lab.a + 0.2158037573 * lab.b);
    const double m = cubed(lab.lightness - 0.1055613458 * lab.a - 0.0638541728 * lab.b);
    const double s = cubed(lab.lightness - 0.0894841775 * lab.a - 1.2914855480 * lab.b);
    return QColor::fromRgbF(
        float(encoded(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s)),
        float(encoded(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s)),
        float(encoded(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s)));
}

QColor mix(const QColor &from, const QColor &to, double share)
{
    const Lab start = of(from.redF(), from.greenF(), from.blueF());
    const Lab end = of(to.redF(), to.greenF(), to.blueF());
    return color({std::lerp(start.lightness, end.lightness, share),
                  std::lerp(start.a, end.a, share), std::lerp(start.b, end.b, share)});
}

double luminance(double red, double green, double blue)
{
    return 0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue);
}

double luminance(const QColor &color)
{
    return luminance(color.redF(), color.greenF(), color.blueF());
}

double luminance(QRgb pixel)
{
    static const std::array<double, 256> kLinear = [] {
        std::array<double, 256> made{};
        for (size_t i = 0; i < made.size(); ++i)
            made[i] = linear(double(i) / 255);
        return made;
    }();
    return 0.2126 * kLinear[qRed(pixel)] + 0.7152 * kLinear[qGreen(pixel)]
        + 0.0722 * kLinear[qBlue(pixel)];
}

}
