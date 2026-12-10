#include "catalog.h"

#include <QCoreApplication>
#include <QDateTime>
#include <QJSEngine>
#include <QLocale>
#include <QTimeZone>

#include "installer/engineclient.h"
#include "installer/zoneclock.h"

using namespace Qt::StringLiterals;

namespace {

constexpr QStringView kUsKeymap = u"us";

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
    m_themes = listed.value(u"themes"_s).toList();
    Q_EMIT listsChanged();
}

QString InstallerCatalog::systemZone() const
{
    return QString::fromLatin1(QTimeZone::systemTimeZoneId());
}
