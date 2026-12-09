#include "spring.h"

#include <QFile>
#include <QHash>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaProperty>

namespace {

struct FeelTable {
    QHash<QString, QPointF> springs, envelopes;
    QHash<QString, double> numbers;
};

QHash<QString, QPointF> pairs(const QJsonObject &table, QStringView first, QStringView second)
{
    QHash<QString, QPointF> out;
    for (auto it = table.begin(); it != table.end(); ++it) {
        const QJsonObject entry = it.value().toObject();
        out.insert(it.key(),
                   QPointF(entry.value(first).toDouble(), entry.value(second).toDouble()));
    }
    return out;
}

FeelTable readFeels()
{
    QFile file(QStringLiteral(":/feels.json"));
    if (!file.open(QIODevice::ReadOnly))
        qFatal("mars-ui: no feels.json in the build");
    QJsonParseError error;
    const QJsonObject root = QJsonDocument::fromJson(file.readAll(), &error).object();
    if (error.error != QJsonParseError::NoError)
        qFatal("mars-ui: feels.json: %s", qPrintable(error.errorString()));
    FeelTable table;
    table.springs = pairs(root.value(u"springs").toObject(), u"response", u"damping");
    table.envelopes = pairs(root.value(u"envelopes").toObject(), u"attack", u"release");
    const QJsonObject numbers = root.value(u"numbers").toObject();
    for (auto it = numbers.begin(); it != numbers.end(); ++it)
        table.numbers.insert(it.key(), it.value().toDouble());
    return table;
}

const FeelTable &feels()
{
    static const FeelTable table = readFeels();
    return table;
}

}

QPointF Feels::spring(const QString &name)
{
    const auto it = feels().springs.constFind(name);
    if (it == feels().springs.cend() || it->x() <= 0 || it->y() <= 0)
        qFatal("mars-ui: feels.json has no spring %s", qPrintable(name));
    return *it;
}

QPointF Feels::envelope(const QString &name)
{
    const auto it = feels().envelopes.constFind(name);
    if (it == feels().envelopes.cend() || it->x() <= 0 || it->y() <= 0)
        qFatal("mars-ui: feels.json has no envelope %s", qPrintable(name));
    return *it;
}

double Feels::number(const QString &name)
{
    const auto it = feels().numbers.constFind(name);
    if (it == feels().numbers.cend())
        qFatal("mars-ui: feels.json has no number %s", qPrintable(name));
    return *it;
}

void Feels::load()
{
    Feels everyFeel;
    const QMetaObject *meta = everyFeel.metaObject();
    for (int i = meta->propertyOffset(); i < meta->propertyCount(); ++i)
        meta->property(i).read(&everyFeel);
}
