#include "wifi.h"

#include <QCoreApplication>
#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusError>
#include <QDBusMetaType>
#include <QDBusObjectPath>
#include <QDBusPendingCallWatcher>
#include <QDBusVariant>
#include <QJSEngine>
#include <QSet>
#include <QStringList>
#include <algorithm>
#include <array>
#include <cstdio>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

constexpr auto kIwd = "net.connman.iwd"_L1;
constexpr auto kRootPath = "/"_L1;
constexpr auto kAgentManagerPath = "/net/connman/iwd"_L1;
constexpr auto kAgentPath = "/com/marslinux/installer/wifi_agent"_L1;
constexpr auto kObjectManager = "org.freedesktop.DBus.ObjectManager"_L1;
constexpr auto kProperties = "org.freedesktop.DBus.Properties"_L1;
constexpr auto kAgentManager = "net.connman.iwd.AgentManager"_L1;
constexpr auto kDevice = "net.connman.iwd.Device"_L1;
constexpr auto kStation = "net.connman.iwd.Station"_L1;
constexpr auto kNetwork = "net.connman.iwd.Network"_L1;
constexpr auto kAlreadyExists = "net.connman.iwd.AlreadyExists"_L1;
constexpr auto kNotFound = "net.connman.iwd.NotFound"_L1;
constexpr std::array kBusy{"net.connman.iwd.Busy"_L1, "net.connman.iwd.InProgress"_L1,
                           "net.connman.iwd.Aborted"_L1};
constexpr auto kOpenType = "open"_L1;
constexpr std::array kJoinableTypes{kOpenType, "psk"_L1};
constexpr std::array kJoinedStates{"connected"_L1, "roaming"_L1};
constexpr std::array kBarFloorsDbm{-60.0, -67.0, -74.0, -81.0};
constexpr double kStrengthPerDbm = 100.0;
constexpr std::chrono::milliseconds kScanEvery{10000};
constexpr std::chrono::milliseconds kCallLimit{25000};
constexpr std::chrono::milliseconds kJoinLimit{40000};

using ManagedObjects = QMap<QDBusObjectPath, QMap<QString, QVariantMap>>;

QDBusMessage iwdCall(const QString &path, const QString &interface, const QString &method)
{
    QDBusMessage call = QDBusMessage::createMethodCall(kIwd, path, interface, method);
    call.setAutoStartService(false);
    return call;
}

bool isError(const QDBusMessage &reply)
{
    return reply.type() == QDBusMessage::ErrorMessage;
}

int barsOf(qint16 strength)
{
    const double dbm = strength / kStrengthPerDbm;
    const auto weakerFloors =
        std::ranges::find_if(kBarFloorsDbm, [dbm](double floor) { return dbm >= floor; });
    return int(kBarFloorsDbm.end() - weakerFloors);
}

template <std::size_t Count>
bool isOneOf(const std::array<QLatin1StringView, Count> &words, const QString &word)
{
    return std::ranges::find(words, word) != words.end();
}

}

InstallerWifi *InstallerWifi::create(QQmlEngine *, QJSEngine *)
{
    static InstallerWifi *wifi = new InstallerWifi(QCoreApplication::instance());
    QJSEngine::setObjectOwnership(wifi, QJSEngine::CppOwnership);
    return wifi;
}

InstallerWifi::InstallerWifi(QObject *parent)
    : QObject(parent)
    , m_iwdWatcher(kIwd, QDBusConnection::systemBus(),
                   QDBusServiceWatcher::WatchForRegistration |
                       QDBusServiceWatcher::WatchForUnregistration)
{
    qDBusRegisterMetaType<Interfaces>();
    qDBusRegisterMetaType<ManagedObjects>();
    m_again.setSingleShot(true);
    m_again.setInterval(kScanEvery);
    connect(&m_again, &QTimer::timeout, this, &InstallerWifi::scan);
    connect(&m_iwdWatcher, &QDBusServiceWatcher::serviceRegistered, this,
            &InstallerWifi::readObjects);
    connect(&m_iwdWatcher, &QDBusServiceWatcher::serviceUnregistered, this,
            &InstallerWifi::iwdGone);
    serveAgent();
    followIwd();
    readObjects();
}

void InstallerWifi::serveAgent()
{
    if (!QDBusConnection::systemBus().registerVirtualObject(kAgentPath, &m_agent))
        std::fprintf(stderr, "mars-installer: can't serve the Wi-Fi password agent\n");
}

void InstallerWifi::followIwd()
{
    QDBusConnection bus = QDBusConnection::systemBus();
    bus.connect(kIwd, kRootPath, kObjectManager, u"InterfacesAdded"_s, this,
                SLOT(addInterfaces(QDBusMessage)));
    bus.connect(kIwd, kRootPath, kObjectManager, u"InterfacesRemoved"_s, this,
                SLOT(removeInterfaces(QDBusMessage)));
    bus.connect(kIwd, {}, kProperties, u"PropertiesChanged"_s, this,
                SLOT(changeProperties(QDBusMessage)));
}

QDBusPendingCallWatcher *InstallerWifi::callIwd(const QDBusMessage &call,
                                                std::chrono::milliseconds limit, Answered answered)
{
    auto *watcher = new QDBusPendingCallWatcher(
        QDBusConnection::systemBus().asyncCall(call, int(limit.count())), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, answered](QDBusPendingCallWatcher *finished) {
                finished->deleteLater();
                (this->*answered)(finished->reply());
            });
    return watcher;
}

void InstallerWifi::setWatching(bool watching)
{
    if (m_watching == watching)
        return;
    m_watching = watching;
    Q_EMIT watchingChanged();
    if (watching)
        lookAround();
    else
        m_again.stop();
}

void InstallerWifi::readObjects()
{
    callIwd(iwdCall(kRootPath, kObjectManager, u"GetManagedObjects"_s), kCallLimit,
            &InstallerWifi::onObjectsRead);
}

void InstallerWifi::onObjectsRead(const QDBusMessage &reply)
{
    if (isError(reply))
        return;
    m_objects.clear();
    const auto objects = qdbus_cast<ManagedObjects>(reply.arguments().value(0));
    for (auto object = objects.cbegin(); object != objects.cend(); ++object)
        m_objects.insert(object.key().path(), object.value());
    registerAgent();
    objectsChanged();
    if (m_watching)
        lookAround();
}

void InstallerWifi::iwdGone()
{
    m_objects.clear();
    m_sightings.clear();
    objectsChanged();
}

void InstallerWifi::registerAgent()
{
    QDBusMessage call = iwdCall(kAgentManagerPath, kAgentManager, u"RegisterAgent"_s);
    call << QVariant::fromValue(QDBusObjectPath(kAgentPath));
    callIwd(call, kCallLimit, &InstallerWifi::onAgentRegistered);
}

void InstallerWifi::onAgentRegistered(const QDBusMessage &reply)
{
    if (!isError(reply) || reply.errorName() == kAlreadyExists)
        return;
    std::fprintf(stderr, "mars-installer: iwd refused the Wi-Fi password agent: %s\n",
                 qPrintable(reply.errorMessage()));
}

void InstallerWifi::addInterfaces(const QDBusMessage &message)
{
    const QList<QVariant> arguments = message.arguments();
    const QString path = arguments.value(0).value<QDBusObjectPath>().path();
    const auto added = qdbus_cast<Interfaces>(arguments.value(1));
    m_objects[path].insert(added);
    objectsChanged();
    if (m_watching && added.contains(kStation))
        lookAround();
}

void InstallerWifi::removeInterfaces(const QDBusMessage &message)
{
    const QList<QVariant> arguments = message.arguments();
    const auto object = m_objects.find(arguments.value(0).value<QDBusObjectPath>().path());
    if (object == m_objects.end())
        return;
    for (const QString &interface : qdbus_cast<QStringList>(arguments.value(1)))
        object->remove(interface);
    if (object->isEmpty())
        m_objects.erase(object);
    objectsChanged();
}

void InstallerWifi::changeProperties(const QDBusMessage &message)
{
    const QList<QVariant> arguments = message.arguments();
    const auto object = m_objects.find(message.path());
    if (object == m_objects.end() || !object->contains(arguments.value(0).toString()))
        return;
    QVariantMap &properties = (*object)[arguments.value(0).toString()];
    const bool wasScanning = properties.value(u"Scanning"_s).toBool();
    properties.insert(qdbus_cast<QVariantMap>(arguments.value(1)));
    for (const QString &dropped : qdbus_cast<QStringList>(arguments.value(2)))
        properties.remove(dropped);
    const bool scanFinished = wasScanning && !properties.value(u"Scanning"_s).toBool();
    objectsChanged();
    if (scanFinished)
        scanEnded();
}

void InstallerWifi::lookAround()
{
    powerDevices();
    scan();
    readOrder();
}

void InstallerWifi::powerDevices()
{
    for (auto object = m_objects.cbegin(); object != m_objects.cend(); ++object) {
        if (!object->contains(kDevice) || object->value(kDevice).value(u"Powered"_s).toBool())
            continue;
        QDBusMessage call = iwdCall(object.key(), kProperties, u"Set"_s);
        call << QString(kDevice) << u"Powered"_s << QVariant::fromValue(QDBusVariant(true));
        callIwd(call, kCallLimit, &InstallerWifi::onPowered);
    }
}

void InstallerWifi::onPowered(const QDBusMessage &reply)
{
    if (isError(reply))
        publish(true);
}

void InstallerWifi::scan()
{
    const QString station = stationPath();
    if (station.isEmpty() || propertiesOf(station, kStation).value(u"Scanning"_s).toBool())
        return;
    if (!m_connected.isEmpty())
        return scanEnded();
    callIwd(iwdCall(station, kStation, u"Scan"_s), kCallLimit, &InstallerWifi::onScanAnswered);
}

void InstallerWifi::onScanAnswered(const QDBusMessage &reply)
{
    if (isError(reply))
        scanEnded();
}

void InstallerWifi::scanEnded()
{
    if (!m_watching)
        return;
    m_scanSettled = true;
    readOrder();
    m_again.start();
}

void InstallerWifi::readOrder()
{
    const QString station = stationPath();
    if (station.isEmpty())
        return;
    callIwd(iwdCall(station, kStation, u"GetOrderedNetworks"_s), kCallLimit,
            &InstallerWifi::onOrderRead);
}

void InstallerWifi::onOrderRead(const QDBusMessage &reply)
{
    if (!isError(reply))
        m_sightings = sightingsOf(reply);
    publish(m_listed || m_scanSettled || !m_sightings.isEmpty());
}

QList<InstallerWifi::Sighting> InstallerWifi::sightingsOf(const QDBusMessage &reply)
{
    QList<Sighting> sightings;
    const auto ordered = reply.arguments().value(0).value<QDBusArgument>();
    ordered.beginArray();
    while (!ordered.atEnd()) {
        QDBusObjectPath network;
        Sighting sighting;
        ordered.beginStructure();
        ordered >> network >> sighting.strength;
        ordered.endStructure();
        sighting.network = network.path();
        sightings.append(sighting);
    }
    ordered.endArray();
    return sightings;
}

void InstallerWifi::objectsChanged()
{
    const bool present = std::ranges::any_of(
        m_objects, [](const Interfaces &interfaces) { return interfaces.contains(kDevice); });
    if (present != m_present) {
        m_present = present;
        Q_EMIT presentChanged();
    }
    publish(m_listed);
}

void InstallerWifi::publish(bool listed)
{
    const QString connected = connectedName();
    QVariantList networks = networksShown(connected);
    if (networks == m_networks && connected == m_connected && listed == m_listed)
        return;
    m_networks = std::move(networks);
    m_connected = connected;
    m_listed = listed;
    Q_EMIT networksChanged();
}

QVariantMap InstallerWifi::propertiesOf(const QString &path, const QString &interface) const
{
    return m_objects.value(path).value(interface);
}

QString InstallerWifi::stationPath() const
{
    const auto station = std::ranges::find_if(
        m_objects, [](const Interfaces &interfaces) { return interfaces.contains(kStation); });
    return station == m_objects.end() ? QString() : station.key();
}

QString InstallerWifi::connectedName() const
{
    const QVariantMap station = propertiesOf(stationPath(), kStation);
    if (!isOneOf(kJoinedStates, station.value(u"State"_s).toString()))
        return {};
    const QString network = station.value(u"ConnectedNetwork"_s).value<QDBusObjectPath>().path();
    return propertiesOf(network, kNetwork).value(u"Name"_s).toString();
}

QVariantMap InstallerWifi::joinableNetwork(const QString &path) const
{
    const QVariantMap network = propertiesOf(path, kNetwork);
    if (!isOneOf(kJoinableTypes, network.value(u"Type"_s).toString()))
        return {};
    return network;
}

QVariantList InstallerWifi::networksShown(const QString &connected) const
{
    QVariantList shown;
    QSet<QString> names;
    for (const Sighting &sighting : m_sightings) {
        const QVariantMap network = joinableNetwork(sighting.network);
        const QString name = network.value(u"Name"_s).toString();
        if (name.isEmpty() || names.contains(name))
            continue;
        names.insert(name);
        shown.append(QVariantMap{{u"ssid"_s, name},
                                 {u"secure"_s, network.value(u"Type"_s).toString() != kOpenType},
                                 {u"bars"_s, barsOf(sighting.strength)},
                                 {u"connected"_s, name == connected}});
    }
    return shown;
}

QString InstallerWifi::joinablePathOf(const QString &ssid) const
{
    const auto sighting = std::ranges::find_if(m_sightings, [this, &ssid](const Sighting &seen) {
        return joinableNetwork(seen.network).value(u"Name"_s).toString() == ssid;
    });
    return sighting == m_sightings.end() ? QString() : sighting->network;
}

void InstallerWifi::join(const QString &ssid, const QString &password)
{
    if (m_joinCall || ssid.isEmpty())
        return;
    const QString network = joinablePathOf(ssid);
    if (network.isEmpty())
        return setJoin({}, u"not_found"_s);
    m_agent.offer(network, password);
    m_gavePassword = !password.isEmpty();
    setJoin(ssid, {});
    m_joinCall =
        callIwd(iwdCall(network, kNetwork, u"Connect"_s), kJoinLimit, &InstallerWifi::onJoined);
}

void InstallerWifi::cancelJoin()
{
    if (!m_joinCall)
        return;
    m_joinCall->disconnect(this);
    m_joinCall->deleteLater();
    m_joinCall = nullptr;
    leaveNetwork();
    endJoin({});
}

void InstallerWifi::onJoined(const QDBusMessage &reply)
{
    m_joinCall = nullptr;
    if (!isError(reply))
        return endJoin({});
    if (QDBusError(reply).type() == QDBusError::NoReply)
        leaveNetwork();
    endJoin(failureOf(reply.errorName(), m_gavePassword));
}

QString InstallerWifi::failureOf(const QString &error, bool gavePassword)
{
    if (error == kNotFound)
        return u"not_found"_s;
    if (std::ranges::find(kBusy, error) != kBusy.end())
        return u"busy"_s;
    return gavePassword ? u"join_failed"_s : u"open_failed"_s;
}

void InstallerWifi::forgetFailure()
{
    if (m_joining.isEmpty())
        setJoin({}, {});
}

void InstallerWifi::leaveNetwork()
{
    const QString station = stationPath();
    if (!station.isEmpty())
        QDBusConnection::systemBus().send(iwdCall(station, kStation, u"Disconnect"_s));
}

void InstallerWifi::endJoin(const QString &failed)
{
    m_agent.withdraw();
    setJoin({}, failed);
}

void InstallerWifi::setJoin(const QString &joining, const QString &failed)
{
    if (m_joining == joining && m_failed == failed)
        return;
    m_joining = joining;
    m_failed = failed;
    Q_EMIT joinChanged();
}
