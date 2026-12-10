#pragma once

#include <QDBusMessage>
#include <QDBusVirtualObject>
#include <QString>

class QDBusConnection;

class InstallerWifiAgent : public QDBusVirtualObject
{
    Q_OBJECT
public:
    void offer(const QString &network, const QString &passphrase);
    void withdraw();

    QString introspect(const QString &path) const override;
    bool handleMessage(const QDBusMessage &message, const QDBusConnection &connection) override;

private:
    QDBusMessage answerTo(const QDBusMessage &request, const QDBusConnection &connection);
    static void wipe(QString &passphrase);

    QString m_network;
    QString m_passphrase;
};
