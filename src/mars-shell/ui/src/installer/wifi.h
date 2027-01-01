#pragma once

#include "wifiagent.h"

#include <QDBusMessage>
#include <QDBusServiceWatcher>
#include <QList>
#include <QMap>
#include <QObject>
#include <QPointer>
#include <QString>
#include <QTimer>
#include <QVariantList>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>
#include <chrono>

class QDBusPendingCallWatcher;
class QJSEngine;
class QQmlEngine;

class InstallerWifi : public QObject
{
    Q_OBJECT
    QML_NAMED_ELEMENT(InstallerWifi)
    QML_SINGLETON
    Q_PROPERTY(bool present READ present NOTIFY presentChanged)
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
    Q_INVOKABLE void forgetFailure();

Q_SIGNALS:
    void presentChanged();
    void watchingChanged();
    void networksChanged();
    void joinChanged();

private Q_SLOTS:
    void addInterfaces(const QDBusMessage &message);
    void removeInterfaces(const QDBusMessage &message);
    void changeProperties(const QDBusMessage &message);

private:
    using Interfaces = QMap<QString, QVariantMap>;
    using Answered = void (InstallerWifi::*)(const QDBusMessage &);
    struct Sighting
    {
        QString network;
        qint16 strength = 0;
    };

    explicit InstallerWifi(QObject *parent = nullptr);
    void serveAgent();
    void followIwd();
    QDBusPendingCallWatcher *callIwd(const QDBusMessage &call, std::chrono::milliseconds limit,
                                     Answered answered);
    void readObjects();
    void onObjectsRead(const QDBusMessage &reply);
    void iwdGone();
    void registerAgent();
    void onAgentRegistered(const QDBusMessage &reply);
    void lookAround();
    void powerDevices();
    void onPowered(const QDBusMessage &reply);
    void scan();
    void onScanAnswered(const QDBusMessage &reply);
    void scanEnded();
    void readOrder();
    void onOrderRead(const QDBusMessage &reply);
    static QList<Sighting> sightingsOf(const QDBusMessage &reply);
    void objectsChanged();
    void publish(bool listed);
    QVariantMap propertiesOf(const QString &path, const QString &interface) const;
    QString stationPath() const;
    QString connectedName() const;
    QVariantMap joinableNetwork(const QString &path) const;
    QVariantList networksShown(const QString &connected) const;
    QString joinablePathOf(const QString &ssid) const;
    void onJoined(const QDBusMessage &reply);
    void leaveNetwork();
    void endJoin(const QString &failed);
    static QString failureOf(const QString &error, bool gavePassword);
    void setJoin(const QString &joining, const QString &failed);

    bool m_present = false;
    bool m_watching = false;
    bool m_listed = false;
    bool m_scanSettled = false;
    QTimer m_again;
    QDBusServiceWatcher m_iwdWatcher;
    InstallerWifiAgent m_agent;
    QMap<QString, Interfaces> m_objects;
    QList<Sighting> m_sightings;
    QPointer<QDBusPendingCallWatcher> m_joinCall;
    bool m_gavePassword = false;
    QVariantList m_networks;
    QString m_joining;
    QString m_failed;
    QString m_connected;
};
