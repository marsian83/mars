#include "look.h"

#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QMetaEnum>

namespace mars {

using namespace Qt::StringLiterals;

namespace {

bool applyColors(QPalette &palette, QPalette::ColorGroup group, const QJsonObject &colors)
{
    const auto roles = QMetaEnum::fromType<QPalette::ColorRole>();
    for (auto it = colors.begin(); it != colors.end(); ++it) {
        bool known = false;
        const int role = roles.keyToValue(it.key().toLatin1().constData(), &known);
        const QColor color = QColor::fromString(it.value().toString());
        if (!known || !color.isValid())
            return false;
        palette.setColor(group, QPalette::ColorRole(role), color);
    }
    return !colors.isEmpty();
}

}

std::optional<Look> parseLook(const QByteArray &json)
{
    const QJsonObject root = QJsonDocument::fromJson(json).object();
    const QJsonObject font = root["font"_L1].toObject();
    const QString text = font["text"_L1].toString();
    const QString code = font["code"_L1].toString();
    const qreal size = font["size"_L1].toDouble();
    if (text.isEmpty() || code.isEmpty() || size <= 0)
        return std::nullopt;

    Look look{std::nullopt, QFont(text), QFont(code)};
    look.text.setPointSizeF(size);
    look.code.setPointSizeF(size);
    look.code.setStyleHint(QFont::TypeWriter);

    if (root.contains("all"_L1)) {
        QPalette palette;
        if (!applyColors(palette, QPalette::All, root["all"_L1].toObject())
            || !applyColors(palette, QPalette::Inactive, root["inactive"_L1].toObject())
            || !applyColors(palette, QPalette::Disabled, root["disabled"_L1].toObject()))
            return std::nullopt;
        look.palette = palette;
    }
    return look;
}

}
