#pragma once

#include <QHash>
#include <QString>
#include <QStringList>

class IconFiles
{
public:
    QString find(const QString &name);
    QStringList folders();
    void forget();

private:
    struct Folder {
        QString path;
        int side = 0;
        bool scalable = false;
        bool symbolic = false;
    };
    struct IconFolders {
        QStringList parents;
        QList<Folder> folders;
    };

    const QStringList &themes();
    const IconFolders &themeNamed(const QString &theme);
    QString inThemes(const QString &name);
    QString inTheme(const QString &theme, const QString &name);

    QHash<QString, QString> m_found;
    QHash<QString, IconFolders> m_themeFolders;
    QStringList m_themes;
};
