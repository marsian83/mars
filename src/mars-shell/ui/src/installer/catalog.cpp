#include "catalog.h"

#include <QColor>
#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QJSEngine>
#include <QDateTime>
#include <QLocale>
#include <QRegularExpression>
#include <QTimeZone>
#include <QXmlStreamReader>
#include <algorithm>
#include <utility>

#include "installer/zoneclock.h"

using namespace Qt::StringLiterals;

namespace {

constexpr QStringView kThemesDir = u"themes";
constexpr QStringView kWallpapersDir = u"wallpapers";
constexpr QStringView kFirstTheme = u"mars";
constexpr QStringView kXkbRules = u"/usr/share/X11/xkb/rules/base.xml";
constexpr QStringView kConsoleKeymaps = u"/usr/share/systemd/kbd-model-map";
constexpr QStringView kSupportedLocales = u"/usr/share/i18n/SUPPORTED";
constexpr QStringView kUnicodeCharset = u"UTF-8";
constexpr QStringView kPairlessKeymap = u"us";
constexpr double kDarkBelow = 0.5;
constexpr int kKeymapColumns = 4;
constexpr int kLocaleColumns = 2;
constexpr QLatin1StringView kWallpaperKinds[] = {QLatin1StringView("jpg"), QLatin1StringView("webp"),
                                                 QLatin1StringView("png")};
constexpr QLatin1StringView kZoneRegions[] = {
    QLatin1StringView("Africa/"),   QLatin1StringView("America/"), QLatin1StringView("Antarctica/"),
    QLatin1StringView("Asia/"),     QLatin1StringView("Atlantic/"), QLatin1StringView("Australia/"),
    QLatin1StringView("Europe/"),   QLatin1StringView("Indian/"),  QLatin1StringView("Pacific/")};

QString unquoted(const QString &value)
{
    const QString trimmed = value.trimmed();
    if (trimmed.size() >= 2 && trimmed.startsWith(u'"') && trimmed.endsWith(u'"'))
        return trimmed.mid(1, trimmed.size() - 2);
    return trimmed;
}

QString wallpaperFor(const QDir &folder, const QString &id)
{
    for (const QLatin1StringView kind : kWallpaperKinds) {
        const QString path = folder.filePath(id + u'.' + kind);
        if (QFileInfo::exists(path))
            return path;
    }
    return {};
}

QVariantMap readScheme(const QString &path, const QDir &wallpapers)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
        return {};
    const QString id = QFileInfo(path).completeBaseName();
    QString name = id;
    QString section;
    QVariantMap colors;
    while (!file.atEnd()) {
        const QString line = QString::fromUtf8(file.readLine()).trimmed();
        if (line.isEmpty() || line.startsWith(u'#'))
            continue;
        if (line.startsWith(u'[')) {
            section = line.mid(1, line.indexOf(u']') - 1);
            continue;
        }
        const qsizetype equals = line.indexOf(u'=');
        if (equals < 0)
            continue;
        const QString key = line.left(equals).trimmed();
        const QString value = unquoted(line.mid(equals + 1));
        if (section.isEmpty() && key == u"name")
            name = value;
        else if (section == u"colors" && QColor::isValidColorName(value))
            colors.insert(key, value);
    }
    if (colors.isEmpty())
        return {};
    const bool dark = QColor::fromString(colors.value(u"bg"_s).toString()).lightnessF() < kDarkBelow;
    return {{u"id"_s, id},
            {u"name"_s, name},
            {u"dark"_s, dark},
            {u"colors"_s, colors},
            {u"wallpaper"_s, wallpaperFor(wallpapers, id)}};
}

QHash<QString, QString> consoleKeymaps()
{
    QHash<QString, QString> keymaps;
    QFile file(kConsoleKeymaps.toString());
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
        return keymaps;
    while (!file.atEnd()) {
        const QString line = QString::fromUtf8(file.readLine()).trimmed();
        if (line.isEmpty() || line.startsWith(u'#'))
            continue;
        const QStringList columns = line.split(QRegularExpression(u"\\s+"_s), Qt::SkipEmptyParts);
        if (columns.size() < kKeymapColumns)
            continue;
        const QString layout = columns.at(1).section(u',', 0, 0);
        const QString variant = columns.at(3) == u"-" ? QString() : columns.at(3).section(u',', 0, 0);
        const QString key = variant.isEmpty() ? layout : layout + u'+' + variant;
        if (!keymaps.contains(key))
            keymaps.insert(key, columns.at(0));
    }
    return keymaps;
}

struct ConfigItem {
    QString name;
    QString shortName;
    QString description;
};

ConfigItem readConfigItem(QXmlStreamReader &xml)
{
    ConfigItem item;
    while (xml.readNextStartElement()) {
        if (xml.name() == u"name")
            item.name = xml.readElementText();
        else if (xml.name() == u"shortDescription")
            item.shortName = xml.readElementText();
        else if (xml.name() == u"description")
            item.description = xml.readElementText();
        else
            xml.skipCurrentElement();
    }
    return item;
}

QVariantMap keyboardEntry(const ConfigItem &layout, const ConfigItem &variant,
                          const QHash<QString, QString> &keymaps)
{
    const QString id = variant.name.isEmpty() ? layout.name : layout.name + u'+' + variant.name;
    const QString paired = keymaps.value(id, keymaps.value(layout.name));
    const QString shortName = variant.shortName.isEmpty() ? layout.shortName : variant.shortName;
    return {{u"id"_s, id},
            {u"layout"_s, layout.name},
            {u"variant"_s, variant.name},
            {u"keymap"_s, paired.isEmpty() ? kPairlessKeymap.toString() : paired},
            {u"startsAsUs"_s, paired.isEmpty()},
            {u"name"_s, variant.description.isEmpty() ? layout.description : variant.description},
            {u"short"_s, shortName.toUpper()}};
}

void readLayout(QXmlStreamReader &xml, const QHash<QString, QString> &keymaps, QVariantList &into)
{
    ConfigItem layout;
    while (xml.readNextStartElement()) {
        if (xml.name() == u"configItem") {
            layout = readConfigItem(xml);
            into.append(keyboardEntry(layout, {}, keymaps));
        } else if (xml.name() == u"variantList") {
            while (xml.readNextStartElement()) {
                if (xml.name() != u"variant") {
                    xml.skipCurrentElement();
                    continue;
                }
                while (xml.readNextStartElement()) {
                    if (xml.name() == u"configItem")
                        into.append(keyboardEntry(layout, readConfigItem(xml), keymaps));
                    else
                        xml.skipCurrentElement();
                }
            }
        } else {
            xml.skipCurrentElement();
        }
    }
}

bool isPlace(const QByteArray &id)
{
    const QLatin1StringView name(id);
    return std::any_of(std::begin(kZoneRegions), std::end(kZoneRegions),
                       [name](QLatin1StringView region) { return name.startsWith(region); });
}

QVariantList readKeyboards()
{
    QVariantList found;
    QFile file(kXkbRules.toString());
    if (!file.open(QIODevice::ReadOnly))
        return found;
    const QHash<QString, QString> keymaps = consoleKeymaps();
    QXmlStreamReader xml(&file);
    while (!xml.atEnd()) {
        xml.readNext();
        if (xml.isStartElement() && xml.name() == u"layout")
            readLayout(xml, keymaps, found);
    }
    return found;
}

QVariantMap zoneEntry(const QByteArray &id, const QDateTime &now)
{
    const QTimeZone zone(id);
    const QLocale::Territory territory = zone.territory();
    const QString name = QString::fromLatin1(id);
    QString city = name.section(u'/', -1);
    city.replace(u'_', u' ');
    return {{u"id"_s, name},
            {u"city"_s, city},
            {u"country"_s,
             territory == QLocale::AnyTerritory ? QString() : QLocale::territoryToString(territory)},
            {u"offset"_s, ZoneClock::offsetText(zone.offsetFromUtc(now))}};
}

QVariantList readZones()
{
    const QDateTime now = QDateTime::currentDateTimeUtc();
    QVariantList found;
    for (const QByteArray &id : QTimeZone::availableTimeZoneIds())
        if (isPlace(id))
            found.append(zoneEntry(id, now));
    found.append(QVariantMap{{u"id"_s, u"UTC"_s},
                             {u"city"_s, u"UTC"_s},
                             {u"country"_s, QString()},
                             {u"offset"_s, ZoneClock::offsetText(0)}});
    return found;
}

QStringList readLocales()
{
    QStringList found;
    QFile file(kSupportedLocales.toString());
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
        return found;
    while (!file.atEnd()) {
        const QStringList fields = QString::fromUtf8(file.readLine()).simplified().split(u' ');
        if (fields.size() >= kLocaleColumns && fields.at(1) == kUnicodeCharset)
            found.append(fields.at(0));
    }
    return found;
}

}

InstallerCatalog *InstallerCatalog::instance()
{
    static InstallerCatalog *catalog = new InstallerCatalog(QCoreApplication::instance());
    return catalog;
}

InstallerCatalog *InstallerCatalog::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(instance(), QJSEngine::CppOwnership);
    return instance();
}

InstallerCatalog::InstallerCatalog(QObject *parent) : QObject(parent) {}

void InstallerCatalog::configure(const QString &dataDir)
{
    m_dataDir = dataDir;
    m_reader.start([this] {
        Lists lists{readKeyboards(), readZones(), readLocales()};
        QMetaObject::invokeMethod(
            this, [this, lists = std::move(lists)]() mutable { take(std::move(lists)); },
            Qt::QueuedConnection);
    });
}

QVariantList InstallerCatalog::themes()
{
    if (m_themes)
        return *m_themes;
    const QDir root(m_dataDir);
    const QDir schemes(root.filePath(kThemesDir.toString()));
    const QDir wallpapers(root.filePath(kWallpapersDir.toString()));
    QVariantList found;
    for (const QString &file : schemes.entryList({u"*.toml"_s}, QDir::Files, QDir::Name)) {
        const QVariantMap scheme = readScheme(schemes.filePath(file), wallpapers);
        if (!scheme.isEmpty())
            found.append(scheme);
    }
    std::stable_sort(found.begin(), found.end(), [](const QVariant &a, const QVariant &b) {
        return a.toMap().value(u"id"_s).toString() == kFirstTheme && b.toMap().value(u"id"_s).toString() != kFirstTheme;
    });
    m_themes = found;
    return found;
}

void InstallerCatalog::take(Lists lists)
{
    m_lists = std::move(lists);
    m_listed = true;
    Q_EMIT listsRead();
}

QString InstallerCatalog::systemZone() const
{
    return QString::fromLatin1(QTimeZone::systemTimeZoneId());
}
