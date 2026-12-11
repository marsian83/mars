#include "icons.h"

#include <QCoreApplication>
#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QIcon>
#include <QJSEngine>
#include <QSettings>
#include <QStandardPaths>

#include <chrono>

#include "appiconimage.h"
#include "appiconpicture.h"
#include "appiconshelf.h"
#include "keptappiconimage.h"
#include "tintedicons.h"

using namespace Qt::StringLiterals;

namespace {

constexpr QSize kUnrequestedIconSize(64, 64);
constexpr std::chrono::milliseconds kChangesSettle{1000};

QString gtkIconThemeName()
{
    const QString settingsFile =
        QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)
        + u"/gtk-4.0/settings.ini"_s;
    if (QFileInfo::exists(settingsFile)) {
        const QSettings settings(settingsFile, QSettings::IniFormat);
        const QString name = settings.value(u"Settings/gtk-icon-theme-name"_s).toString();
        if (!name.isEmpty())
            return name;
    }
    return u"Adwaita"_s;
}

}

void IconTheme::setup()
{
    const QString name = gtkIconThemeName();
    QStringList paths = QIcon::themeSearchPaths();
    const QString local = QDir::homePath() + u"/.local/share/icons"_s;
    if (!paths.contains(local))
        paths.prepend(local);
    QIcon::setThemeSearchPaths(paths);
    QIcon::setThemeName(name);
    QIcon::setFallbackThemeName(u"hicolor"_s);
    QStringList pix = QIcon::fallbackSearchPaths();
    pix << u"/usr/share/pixmaps"_s;
    QIcon::setFallbackSearchPaths(pix);
}

QPixmap IconProvider::requestPixmap(const QString &id, QSize *size, const QSize &requested)
{
    const QString name = QUrl::fromPercentEncoding(id.toUtf8());
    const QSize want =
        requested.isValid() && !requested.isEmpty() ? requested : kUnrequestedIconSize;
    const QString file = IconTheme::instance()->file(name);
    QPixmap pm = file.isEmpty() ? QPixmap() : QIcon(file).pixmap(want);
    if (!pm.isNull() && pm.size() != want)
        pm = pm.scaled(want, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    if (size)
        *size = pm.size();
    return pm;
}

IconTheme::IconTheme(QObject *parent) : QObject(parent)
{
    m_settled.setSingleShot(true);
    m_settled.setInterval(kChangesSettle);
    connect(&m_settled, &QTimer::timeout, this, &IconTheme::lookAgain);
    connect(&m_watcher, &QFileSystemWatcher::directoryChanged, &m_settled,
            qOverload<>(&QTimer::start));
    watch();
}

IconTheme *IconTheme::instance()
{
    static IconTheme *theme = new IconTheme(QCoreApplication::instance());
    return theme;
}

IconTheme *IconTheme::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(instance(), QJSEngine::CppOwnership);
    return instance();
}

void IconTheme::watch()
{
    QStringList folders =
        m_files.folders() + QStandardPaths::standardLocations(QStandardPaths::ApplicationsLocation);
    const QStringList watched = m_watcher.directories();
    folders.removeIf([&watched](const QString &folder) {
        return watched.contains(folder) || !QFileInfo(folder).isDir();
    });
    folders.removeDuplicates();
    if (!folders.isEmpty())
        m_watcher.addPaths(folders);
}

void IconTheme::lookAgain()
{
    m_files.forget();
    m_own.clear();
    watch();
    moveOn();
}

void IconTheme::moveOn()
{
    ++m_revision;
    Q_EMIT revisionChanged();
}

void IconTheme::readTintedIcons(const QString &file)
{
    if (file == m_tintedIcons)
        return;
    m_tintedIcons = file;
    TintedIcons::instance().read(file);
    moveOn();
}

QString IconTheme::logo(const QVariant &names, const QString &file, int)
{
    const auto stem = [](const QString &path) { return QFileInfo(path).completeBaseName(); };
    const auto holds = [](const QString &name) { return TintedIcons::instance().holds(name); };
    for (const QVariant &listed : names.toList()) {
        const QString name = listed.toString();
        const QString logo = name.startsWith(u'/') ? stem(name) : name;
        if (holds(logo))
            return logo;
    }
    if (file.isEmpty())
        return {};
    return holds(stem(file)) ? stem(file) : m_files.find(stem(file) + u"-symbolic"_s);
}

QString IconTheme::first(const QVariant &names, int)
{
    for (const QVariant &listed : names.toList()) {
        const QString name = listed.toString();
        if (!file(name).isEmpty())
            return name;
    }
    return {};
}

QString IconTheme::firstFile(const QVariant &names, int revision)
{
    return file(first(names, revision));
}

bool IconTheme::own(const QString &file, int)
{
    const QFileInfo info(file);
    if (!info.fileName().startsWith(u"com.marslinux.") || info.suffix() != u"svg")
        return false;
    const auto known = m_own.constFind(file);
    if (known != m_own.constEnd())
        return *known;
    QFile svg(file);
    return *m_own.insert(file, svg.open(QIODevice::ReadOnly) && appicon::hasBothInks(svg.readAll()));
}

QUrl IconTheme::picture(const QString &look, const QString &file, int pixels, bool small, int) const
{
    const bool blank = file.isEmpty();
    const QFileInfo drawnFrom(file.startsWith(u'/') ? file : m_tintedIcons);
    const qint64 modified = blank ? 0 : drawnFrom.lastModified().toMSecsSinceEpoch();
    const QString id = AppIconAsked{look, file, modified, pixels, small}.id();
    const bool atOnce = blank || AppIconShelf::instance().holds(id);
    const QString provider =
        atOnce ? KeptAppIconImageProvider::providerId() : AppIconImageProvider::providerId();
    return QUrl(u"image://%1/%2"_s.arg(provider, id));
}
