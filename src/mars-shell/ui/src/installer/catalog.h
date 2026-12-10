#pragma once

#include <QObject>
#include <QString>
#include <QStringList>
#include <QUrl>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;

class InstallerCatalog : public QObject
{
    Q_OBJECT
    QML_NAMED_ELEMENT(Catalog)
    QML_SINGLETON
    Q_PROPERTY(QVariantList themes READ themes NOTIFY listsChanged)
    Q_PROPERTY(QVariantList keyboards READ keyboards NOTIFY listsChanged)
    Q_PROPERTY(QVariantList zones READ zones NOTIFY listsChanged)
    Q_PROPERTY(QStringList locales READ locales NOTIFY listsChanged)
    Q_PROPERTY(QString systemZone READ systemZone CONSTANT)
    Q_PROPERTY(QUrl dataFolder READ dataFolder CONSTANT)
public:
    static InstallerCatalog *instance();
    static InstallerCatalog *create(QQmlEngine *, QJSEngine *);

    void configure(const QString &dataDir);
    QVariantList themes() const { return m_themes; }
    QVariantList keyboards() const { return m_keyboards; }
    QVariantList zones() const { return m_zones; }
    QStringList locales() const { return m_locales; }
    QString systemZone() const;
    QUrl dataFolder() const { return QUrl::fromLocalFile(m_dataDir + u'/'); }

Q_SIGNALS:
    void listsChanged();

private:
    explicit InstallerCatalog(QObject *parent = nullptr);
    void takeEngineLists();

    QString m_dataDir;
    QVariantList m_themes;
    QVariantList m_keyboards;
    QVariantList m_zones;
    QStringList m_locales;
};
