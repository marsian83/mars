#pragma once

#include <QObject>
#include <QPointer>
#include <QProcess>
#include <QString>
#include <QTimer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>
#include <chrono>

class QJSEngine;
class QQmlEngine;

class InstallerWifi : public QObject
{
    Q_OBJECT
    QML_NAMED_ELEMENT(Wifi)
    QML_SINGLETON
    Q_PROPERTY(bool present READ present CONSTANT)
    Q_PROPERTY(bool watching READ watching WRITE setWatching NOTIFY watchingChanged)
    Q_PROPERTY(QVariantList networks READ networks NOTIFY networksChanged)
    Q_PROPERTY(bool listed READ listed NOTIFY networksChanged)
    Q_PROPERTY(QString joining READ joining NOTIFY joinChanged)
    Q_PROPERTY(QString failed READ failed NOTIFY joinChanged)
    Q_PROPERTY(QString connected READ connected NOTIFY networksChanged)
public:
    static InstallerWifi *create(QQmlEngine *, QJSEngine *);

    bool present() const { return m_present; }
    bool watching() const { return m_watching; }
    void setWatching(bool watching);
    QVariantList networks() const { return m_networks; }
    bool listed() const { return m_listed; }
    QString joining() const { return m_joining; }
    QString failed() const { return m_failed; }
    QString connected() const { return m_connected; }

    Q_INVOKABLE void join(const QString &ssid, const QString &password);
    Q_INVOKABLE void cancelJoin();

Q_SIGNALS:
    void watchingChanged();
    void networksChanged();
    void joinChanged();

private:
    explicit InstallerWifi(QObject *parent = nullptr);
    void list();
    void startNmcli(QPointer<QProcess> &slot, const QStringList &arguments,
                    std::chrono::milliseconds limit, void (InstallerWifi::*ended)(int));
    void onListed(int exitCode);
    void onJoined(int exitCode);
    void setJoin(const QString &joining, const QString &failed);

    bool m_present = false;
    bool m_watching = false;
    bool m_joinCancelled = false;
    bool m_listed = false;
    QTimer m_again;
    QPointer<QProcess> m_lister;
    QPointer<QProcess> m_joiner;
    QVariantList m_networks;
    QString m_joining;
    QString m_failed;
    QString m_connected;
};
