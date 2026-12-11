#include "iconfile.h"

#include <QFileInfo>
#include <QIcon>
#include <QSettings>

using namespace Qt::StringLiterals;

namespace {

constexpr int kAmpleSide = 256;
constexpr int kAmpleRank = 1'000'000;
constexpr int kScalableRank = 2'000'000;
constexpr auto kSymbolic = "symbolic"_L1;

QStringList themeRoots()
{
    QStringList roots = QIcon::themeSearchPaths();
    roots.removeIf([](const QString &root) { return root.startsWith(u':'); });
    return roots;
}

int rankOfSide(int side)
{
    return side >= kAmpleSide ? kAmpleRank - side : side;
}

}

QString IconFiles::find(const QString &name)
{
    if (name.startsWith(u'/'))
        return QFileInfo::exists(name) ? name : QString();
    if (name.isEmpty())
        return {};
    const auto known = m_found.constFind(name);
    if (known != m_found.constEnd())
        return *known;
    return *m_found.insert(name, inThemes(name));
}

QStringList IconFiles::folders()
{
    QStringList folders = QIcon::fallbackSearchPaths();
    for (const QString &root : themeRoots()) {
        folders << root;
        for (const QString &theme : themes())
            folders << root + u'/' + theme;
    }
    return folders;
}

void IconFiles::forget()
{
    m_found.clear();
    m_themeFolders.clear();
    m_themes.clear();
}

const QStringList &IconFiles::themes()
{
    if (!m_themes.isEmpty())
        return m_themes;
    const QString fallback = u"hicolor"_s;
    QStringList waiting{QIcon::themeName()};
    while (!waiting.isEmpty()) {
        const QString theme = waiting.takeFirst();
        if (theme.isEmpty() || theme == fallback || m_themes.contains(theme))
            continue;
        m_themes << theme;
        waiting << themeNamed(theme).parents;
    }
    m_themes << fallback;
    return m_themes;
}

QString IconFiles::inThemes(const QString &name)
{
    for (const QString &theme : themes()) {
        const QString file = inTheme(theme, name);
        if (!file.isEmpty())
            return file;
    }
    for (const QString &folder : QIcon::fallbackSearchPaths()) {
        for (const auto ending : {".svg"_L1, ".png"_L1, ".xpm"_L1}) {
            const QString loose = folder + u'/' + name + ending;
            if (QFileInfo::exists(loose))
                return loose;
        }
    }
    return {};
}

QString IconFiles::inTheme(const QString &theme, const QString &name)
{
    const bool symbolic = name.endsWith(u"-symbolic");
    QString best;
    int bestRank = -1;
    const auto consider = [&best, &bestRank](const QString &file, int rank) {
        if (rank > bestRank && QFileInfo::exists(file)) {
            best = file;
            bestRank = rank;
        }
    };
    for (const Folder &folder : themeNamed(theme).folders) {
        if (!symbolic && folder.symbolic)
            continue;
        const QString start = folder.path + u'/' + name;
        const int rank = rankOfSide(folder.side);
        consider(start + u".svg"_s, folder.scalable ? kScalableRank + folder.side : rank);
        consider(start + u".png"_s, rank);
    }
    return best;
}

const IconFiles::IconFolders &IconFiles::themeNamed(const QString &theme)
{
    const auto known = m_themeFolders.constFind(theme);
    if (known != m_themeFolders.constEnd())
        return *known;
    IconFolders found;
    const QStringList roots = themeRoots();
    for (const QString &root : roots) {
        const QString index = root + u'/' + theme + u"/index.theme"_s;
        if (!QFileInfo::exists(index))
            continue;
        const QSettings file(index, QSettings::IniFormat);
        found.parents = file.value(u"Icon Theme/Inherits"_s).toStringList();
        const QStringList listed = file.value(u"Icon Theme/Directories"_s).toStringList()
            + file.value(u"Icon Theme/ScaledDirectories"_s).toStringList();
        for (const QString &inside : listed) {
            const int size = file.value(inside + u"/Size"_s).toInt();
            const int scale = file.value(inside + u"/Scale"_s, 1).toInt();
            const bool scalable = file.value(inside + u"/Type"_s).toString() == u"Scalable";
            for (const QString &place : roots) {
                const QString path = place + u'/' + theme + u'/' + inside;
                if (!inside.isEmpty() && QFileInfo(path).isDir())
                    found.folders.push_back(
                        {path, size * scale, scalable, inside.contains(kSymbolic)});
            }
        }
        break;
    }
    return *m_themeFolders.insert(theme, found);
}
