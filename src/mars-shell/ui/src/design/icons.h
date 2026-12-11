#pragma once

#include <QFileSystemWatcher>
#include <QHash>
#include <QObject>
#include <QQuickImageProvider>
#include <QTimer>
#include <QUrl>
#include <QtQml/qqmlregistration.h>

#include "iconfile.h"

class QJSEngine;
class QQmlEngine;

class IconProvider : public QQuickImageProvider
{
public:
    IconProvider() : QQuickImageProvider(QQuickImageProvider::Pixmap) {}
    QPixmap requestPixmap(const QString &id, QSize *size, const QSize &requested) override;
};

class IconTheme : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(int revision READ revision NOTIFY revisionChanged)
public:
    static IconTheme *instance();
    static IconTheme *create(QQmlEngine *, QJSEngine *);
    static void setup();

    int revision() const { return m_revision; }
    QString file(const QString &name) { return m_files.find(name); }

    Q_INVOKABLE QString first(const QVariant &names, int revision);
    Q_INVOKABLE QString firstFile(const QVariant &names, int revision);
    Q_INVOKABLE QString logo(const QVariant &names, const QString &file, int revision);
    Q_INVOKABLE void readTintedIcons(const QString &file);
    Q_INVOKABLE bool own(const QString &file, int revision);
    Q_INVOKABLE QUrl picture(const QString &look, const QString &file, int pixels, bool small,
                             int revision) const;

Q_SIGNALS:
    void revisionChanged();

private:
    explicit IconTheme(QObject *parent);
    void watch();
    void lookAgain();
    void moveOn();

    IconFiles m_files;
    QHash<QString, bool> m_own;
    QFileSystemWatcher m_watcher;
    QTimer m_settled;
    QString m_tintedIcons;
    int m_revision = 0;
};
