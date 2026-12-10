#include "catalog.h"

#include <QColor>
#include <QCoreApplication>
#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJSEngine>
#include <QLocale>
#include <QTimeZone>
#include <algorithm>

#include "installer/engineclient.h"
#include "installer/zoneclock.h"

using namespace Qt::StringLiterals;

namespace {

constexpr QStringView kThemesDir = u"themes";
constexpr QStringView kWallpapersDir = u"wallpapers";
constexpr QStringView kFirstTheme = u"mars";
constexpr QStringView kUsKeymap = u"us";
constexpr double kDarkBelow = 0.5;
constexpr QLatin1StringView kWallpaperKinds[] = {QLatin1StringView("jpg"), QLatin1StringView("webp"),
                                                 QLatin1StringView("png")};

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

QVariantMap keyboardEntry(const QVariantMap &listed)
{
    const QString layout = listed.value(u"layout"_s).toString();
    const QString variant = listed.value(u"variant"_s).toString();
    const QString keymap = listed.value(u"console_keymap"_s).toString();
    const bool startsAsUs = keymap.isEmpty() || (keymap == kUsKeymap && layout != kUsKeymap);
    return {{u"id"_s, variant.isEmpty() ? layout : layout + u'+' + variant},
            {u"layout"_s, layout},
            {u"variant"_s, variant},
            {u"keymap"_s, keymap},
            {u"startsAsUs"_s, startsAsUs},
            {u"name"_s, listed.value(u"name"_s)},
            {u"short"_s, layout.toUpper()}};
}

QString countryName(const QString &code)
{
    const QLocale::Territory territory = QLocale::codeToTerritory(code);
    return territory == QLocale::AnyTerritory ? QString() : QLocale::territoryToString(territory);
}

QVariantMap zoneEntry(const QVariantMap &listed, const QDateTime &now)
{
    const QString id = listed.value(u"id"_s).toString();
    QString city = id.section(u'/', -1);
    city.replace(u'_', u' ');
    return {{u"id"_s, id},
            {u"city"_s, city},
            {u"country"_s, countryName(listed.value(u"country_code"_s).toString())},
            {u"offset"_s, ZoneClock::offsetText(QTimeZone(id.toUtf8()).offsetFromUtc(now))}};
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

InstallerCatalog::InstallerCatalog(QObject *parent) : QObject(parent)
{
    connect(EngineClient::instance(), &EngineClient::catalogChanged, this,
            &InstallerCatalog::takeEngineLists);
}

void InstallerCatalog::configure(const QString &dataDir)
{
    m_dataDir = dataDir;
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

void InstallerCatalog::takeEngineLists()
{
    const QVariantMap listed = EngineClient::instance()->catalog();
    const QDateTime now = QDateTime::currentDateTimeUtc();
    m_keyboards.clear();
    for (const QVariant &keyboard : listed.value(u"keyboards"_s).toList())
        m_keyboards.append(keyboardEntry(keyboard.toMap()));
    m_zones.clear();
    for (const QVariant &zone : listed.value(u"zones"_s).toList())
        m_zones.append(zoneEntry(zone.toMap(), now));
    m_locales = listed.value(u"locales"_s).toStringList();
    Q_EMIT listsChanged();
}

QString InstallerCatalog::systemZone() const
{
    return QString::fromLatin1(QTimeZone::systemTimeZoneId());
}
