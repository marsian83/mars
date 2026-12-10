#include "wifiagent.h"

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusObjectPath>

using namespace Qt::StringLiterals;

namespace {

constexpr auto kIwd = "net.connman.iwd"_L1;
constexpr auto kAgent = "net.connman.iwd.Agent"_L1;
constexpr auto kRequestPassphrase = "RequestPassphrase"_L1;
constexpr auto kCancel = "Cancel"_L1;
constexpr auto kCanceled = "net.connman.iwd.Agent.Error.Canceled"_L1;
constexpr auto kNothingOffered = "no password was given for this network"_L1;
constexpr auto kIntrospection = R"(<interface name="net.connman.iwd.Agent">
  <method name="Release"/>
  <method name="RequestPassphrase">
    <arg name="network" type="o" direction="in"/>
    <arg type="s" direction="out"/>
  </method>
  <method name="Cancel">
    <arg name="reason" type="s" direction="in"/>
  </method>
</interface>
)"_L1;

}

void InstallerWifiAgent::offer(const QString &network, const QString &passphrase)
{
    m_network = network;
    m_passphrase = passphrase;
}

void InstallerWifiAgent::withdraw()
{
    m_network.clear();
    wipe(m_passphrase);
}

void InstallerWifiAgent::wipe(QString &passphrase)
{
    passphrase.fill(QChar());
    passphrase.clear();
}

QString InstallerWifiAgent::introspect(const QString &) const
{
    return kIntrospection;
}

bool InstallerWifiAgent::handleMessage(const QDBusMessage &message,
                                       const QDBusConnection &connection)
{
    if (message.interface() != kAgent)
        return false;
    if (message.member() == kCancel)
        withdraw();
    if (message.isReplyRequired())
        connection.send(answerTo(message, connection));
    return true;
}

QDBusMessage InstallerWifiAgent::answerTo(const QDBusMessage &request,
                                          const QDBusConnection &connection)
{
    if (request.member() != kRequestPassphrase)
        return request.createReply();
    const QString network = request.arguments().value(0).value<QDBusObjectPath>().path();
    const bool fromIwd = request.service() == connection.interface()->serviceOwner(kIwd).value();
    if (!fromIwd || network != m_network || m_passphrase.isEmpty())
        return request.createErrorReply(kCanceled, kNothingOffered);
    QDBusMessage reply = request.createReply(m_passphrase);
    withdraw();
    return reply;
}
