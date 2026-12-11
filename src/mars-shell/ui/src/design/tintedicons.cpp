#include "tintedicons.h"

#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMutexLocker>

using namespace Qt::StringLiterals;

namespace {

QByteArray svgOf(const QJsonArray &paths)
{
    QByteArray svg = R"(<svg viewBox="0 0 24 24">)";
    for (const QJsonValue &path : paths) {
        svg += path["evenodd"_L1].toBool() ? R"(<path fill-rule="evenodd" d=")" : R"(<path d=")";
        svg += path["d"_L1].toString().toHtmlEscaped().toUtf8() + R"("/>)";
    }
    return svg + "</svg>";
}

QHash<QString, QByteArray> svgsIn(const QString &file)
{
    QHash<QString, QByteArray> svgs;
    QFile set(file);
    if (file.isEmpty() || !set.open(QIODevice::ReadOnly))
        return svgs;
    const QJsonArray icons = QJsonDocument::fromJson(set.readAll())["icons"_L1].toArray();
    for (const QJsonValue &icon : icons) {
        const QByteArray svg = svgOf(icon["paths"_L1].toArray());
        const QJsonArray ids = icon["ids"_L1].toArray();
        for (const QJsonValue &id : ids)
            svgs.insert(id.toString().toLower(), svg);
    }
    return svgs;
}

}

TintedIcons &TintedIcons::instance()
{
    static TintedIcons icons;
    return icons;
}

void TintedIcons::read(const QString &file)
{
    QHash<QString, QByteArray> svgs = svgsIn(file);
    const QMutexLocker locked(&m_lock);
    m_svgs.swap(svgs);
}

bool TintedIcons::holds(const QString &name)
{
    const QMutexLocker locked(&m_lock);
    return m_svgs.contains(name.toLower());
}

QByteArray TintedIcons::svg(const QString &name)
{
    const QMutexLocker locked(&m_lock);
    return m_svgs.value(name.toLower());
}
