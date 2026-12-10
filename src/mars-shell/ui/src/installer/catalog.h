#pragma once

#include <QObject>
#include <QString>
#include <QStringList>
#include <QThreadPool>
#include <QUrl>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>
#include <optional>

class QJSEngine;
class QQmlEngine;

class InstallerCatalog : public QObject
{
    Q_OBJECT
    QML_NAMED_ELEMENT(Catalog)
    QML_SINGLETON
    Q_PROPERTY(QVariantList themes READ themes CONSTANT)
    Q_PROPERTY(bool listed READ listed NOTIFY listsRead)
    Q_PROPERTY(QVariantList keyboards READ keyboards NOTIFY listsRead)
    Q_PROPERTY(QVariantList zones READ zones NOTIFY listsRead)
    Q_PROPERTY(QStringList locales READ locales NOTIFY listsRead)
    Q_PROPERTY(QString systemZone READ systemZone CONSTANT)
    Q_PROPERTY(QUrl dataFolder READ dataFolder CONSTANT)
public:
    struct Lists {
        QVariantList keyboards;
        QVariantList zones;
        QStringList locales;
    };

    static InstallerCatalog *instance();
    static InstallerCatalog *create(QQmlEngine *, QJSEngine *);

    void configure(const QString &dataDir);
    QVariantList themes();
    bool listed() const { return m_listed; }
    QVariantList keyboards() const { return m_lists.keyboards; }
    QVariantList zones() const { return m_lists.zones; }
    QStringList locales() const { return m_lists.locales; }
    QString systemZone() const;
    QUrl dataFolder() const { return QUrl::fromLocalFile(m_dataDir + u'/'); }

Q_SIGNALS:
    void listsRead();

private:
    explicit InstallerCatalog(QObject *parent = nullptr);
    void take(Lists lists);

    QString m_dataDir;
    std::optional<QVariantList> m_themes;
    Lists m_lists;
    bool m_listed = false;
    QThreadPool m_reader;
};
