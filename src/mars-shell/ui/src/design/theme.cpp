#include "theme.h"

#include <QCoreApplication>
#include <QFile>
#include <QJSEngine>
#include <QRegularExpression>
#include <QStandardPaths>
#include <optional>
#include <utility>

#include "core/client.h"
#include "design/oklab.h"
#include "design/savedlook.h"
#include "motion/spring.h"

using namespace Qt::StringLiterals;

namespace {

const QHash<QString, QColor> &shippedPalette()
{
    static const QHash<QString, QColor> c = {
        {u"bg"_s, QColor(0x2E3440)},
        {u"bg_alt"_s, QColor(0x3B4252)},
        {u"surface"_s, QColor(0x434C5E)},
        {u"overlay"_s, QColor(0x4C566A)},
        {u"fg"_s, QColor(0xD8DEE9)},
        {u"fg_alt"_s, QColor(0xE5E9F0)},
        {u"fg_bright"_s, QColor(0xECEFF4)},
        {u"teal"_s, QColor(0x8FBCBB)},
        {u"accent"_s, QColor(0x88C0D0)},
        {u"accent_alt"_s, QColor(0x81A1C1)},
        {u"accent_dim"_s, QColor(0x5E81AC)},
        {u"red"_s, QColor(0xBF616A)},
        {u"orange"_s, QColor(0xD08770)},
        {u"yellow"_s, QColor(0xEBCB8B)},
        {u"green"_s, QColor(0xA3BE8C)},
        {u"purple"_s, QColor(0xB48EAD)},
        {u"border_glow"_s, QColor::fromRgba(0xAE88C0D0)},
    };
    return c;
}

QColor fromCssHex(const QString &hex)
{
    bool ok = false;
    const uint v = hex.toUInt(&ok, 16);
    if (!ok)
        return {};
    constexpr int kNibbleToByte = 17;
    switch (hex.size()) {
    case 3:
        return QColor(((v >> 8) & 0xF) * kNibbleToByte, ((v >> 4) & 0xF) * kNibbleToByte,
                      (v & 0xF) * kNibbleToByte);
    case 6:
        return QColor((v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF);
    case 8:
        return QColor((v >> 24) & 0xFF, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF);
    default:
        return {};
    }
}

std::optional<QColor> fromCssRgbFunction(const QString &css)
{
    static const QRegularExpression rgbFunction(
        uR"(^rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*(?:,\s*([\d.]+)\s*)?\)$)"_s);
    const auto match = rgbFunction.match(css);
    if (!match.hasMatch())
        return std::nullopt;
    const auto channel = [&match](int i) { return int(match.captured(i).toDouble()); };
    QColor c(channel(1), channel(2), channel(3));
    if (!match.captured(4).isEmpty())
        c.setAlphaF(float(match.captured(4).toDouble()));
    return c;
}

constexpr std::chrono::milliseconds kBlendFrame{8};
constexpr QStringView kSavedPart = u"saved";
constexpr double kDarkBelowLuminance = 0.5;

QVariantMap renderedColors()
{
    QFile file(QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) +
               u"/mars/theme/colors.css"_s);
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
        return {};
    static const QRegularExpression definition(uR"(@define-color\s+(\S+)\s+([^;\n]+))"_s);
    QVariantMap colors;
    for (auto it = definition.globalMatch(QString::fromUtf8(file.readAll())); it.hasNext();) {
        const auto match = it.next();
        colors.insert(match.captured(1), match.captured(2).trimmed());
    }
    return colors;
}

bool isDarkBackground(const QColor &bg)
{
    const double luminance = 0.2126 * bg.redF() + 0.7152 * bg.greenF() + 0.0722 * bg.blueF();
    return luminance < kDarkBelowLuminance;
}

}

Theme *Theme::instance()
{
    static Theme *t = new Theme({}, QCoreApplication::instance());
    return t;
}

Theme *Theme::create(QQmlEngine *engine, QJSEngine *)
{
    if (qobject_cast<SavedLookEngine *>(engine))
        return new Theme(kSavedPart.toString(), engine);
    QJSEngine::setObjectOwnership(instance(), QJSEngine::CppOwnership);
    return instance();
}

Theme::Theme(const QString &part, QObject *parent)
    : QObject(parent)
    , m_part(part)
    , m_colors(paletteFrom(renderedColors()))
    , m_dark(isDarkBackground(m_colors.value(u"bg"_s)))
{
    m_blendTimer.setTimerType(Qt::PreciseTimer);
    m_blendTimer.setInterval(kBlendFrame);
    connect(&m_blendTimer, &QTimer::timeout, this, &Theme::blendStep);
    m_topic = CoreClient::instance()->acquire(u"theme"_s);
    connect(m_topic, &TopicData::changed, this, &Theme::reload);
    reload();
}

QHash<QString, QColor> Theme::paletteFrom(const QVariantMap &given)
{
    QHash<QString, QColor> colors = shippedPalette();
    for (auto it = given.begin(); it != given.end(); ++it) {
        const QColor c = parse(it.value().toString());
        if (c.isValid())
            colors.insert(it.key(), c);
    }
    return colors;
}

void Theme::reload()
{
    if (!m_topic || !m_topic->ready)
        return;
    const QVariantMap look =
        m_part.isEmpty() ? m_topic->state : m_topic->state.value(m_part).toMap();
    if (look.isEmpty())
        return;
    show(paletteFrom(look.value(u"colors"_s).toMap()), look.value(u"dark"_s, true).toBool());
}

void Theme::show(const QHash<QString, QColor> &colors, bool dark)
{
    m_dark = dark;
    const bool first = !std::exchange(m_loaded, true);
    if (colors == (m_blendTimer.isActive() ? m_blendTo : m_colors))
        return;
    if (first) {
        m_colors = colors;
        Q_EMIT changed();
        return;
    }
    blendTo(colors);
}

void Theme::blendTo(const QHash<QString, QColor> &target)
{
    m_blendFrom = m_colors;
    m_blendTo = target;
    m_blendDone = 0;
    m_blendSpeed = 0;
    m_blendClock.start();
    m_blendTimer.start();
}

void Theme::blendStep()
{
    const double dt = m_blendClock.restart() / 1000.0;
    const QPointF feel = Feels::glide();
    double k = 0, c = 0;
    motion::stiffness(feel.x(), feel.y(), k, c);
    const bool moving = motion::step(m_blendDone, m_blendSpeed, 1, k, c, dt);
    for (auto it = m_blendTo.begin(); it != m_blendTo.end(); ++it)
        m_colors.insert(it.key(),
                        mix(m_blendFrom.value(it.key(), it.value()), it.value(), m_blendDone));
    if (!moving) {
        m_colors = m_blendTo;
        m_blendTimer.stop();
    }
    Q_EMIT changed();
}

bool Theme::dark() const
{
    return m_dark;
}

bool Theme::ready() const
{
    return m_topic && m_topic->ready;
}

QColor Theme::color(QStringView name) const
{
    return m_colors.value(name.toString(), QColor(Qt::white));
}

QColor Theme::alpha(const QColor &c, double a)
{
    QColor out = c;
    out.setAlphaF(float(std::clamp(c.alphaF() * a, 0.0, 1.0)));
    return out;
}

QColor Theme::shade(const QColor &c, double f)
{
    float hue, saturation, lightness, alpha;
    c.getHslF(&hue, &saturation, &lightness, &alpha);
    const auto scaled = [f](float part) { return std::clamp(float(part * f), 0.f, 1.f); };
    return QColor::fromHslF(hue, scaled(saturation), scaled(lightness), alpha);
}

QColor Theme::mix(const QColor &a, const QColor &b, double t)
{
    auto lerp = [t](float x, float y) { return float(x + (y - x) * t); };
    return QColor::fromRgbF(lerp(a.redF(), b.redF()), lerp(a.greenF(), b.greenF()),
                            lerp(a.blueF(), b.blueF()), lerp(a.alphaF(), b.alphaF()));
}

QColor Theme::mixEvenly(const QColor &a, const QColor &b, double t)
{
    return oklab::mix(a, b, t);
}

QColor Theme::parse(const QString &css)
{
    const QString trimmed = css.trimmed();
    if (trimmed.startsWith(u'#'))
        return fromCssHex(trimmed.mid(1));
    if (const std::optional<QColor> c = fromCssRgbFunction(trimmed))
        return *c;
    return QColor::fromString(trimmed);
}
