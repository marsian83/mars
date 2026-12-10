#include "wifi.h"

#include <QCoreApplication>
#include <QDir>
#include <QHash>
#include <QJSEngine>
#include <algorithm>
#include <chrono>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

constexpr QStringView kNmcli = u"nmcli";
constexpr std::chrono::milliseconds kListEvery{10000};
constexpr int kJoinWaitSeconds = 30;
constexpr std::chrono::milliseconds kListLimit{20000};
constexpr std::chrono::milliseconds kJoinLimit{(kJoinWaitSeconds + 10) * 1000};
constexpr int kStoppedExit = -1;
constexpr QStringView kWirelessDevices = u"/sys/class/ieee80211";
constexpr int kFields = 4;
constexpr int kNotFoundExit = 10;
constexpr int kBarsMost = 4;
constexpr int kSignalMost = 100;

QStringList splitTerse(const QString &line)
{
    QStringList fields;
    QString field;
    for (qsizetype i = 0; i < line.size(); ++i) {
        const QChar c = line.at(i);
        if (c == u'\\' && i + 1 < line.size()) {
            field += line.at(++i);
        } else if (c == u':') {
            fields.append(field);
            field.clear();
        } else {
            field += c;
        }
    }
    fields.append(field);
    return fields;
}

int barsOf(int signal)
{
    return std::clamp((signal * kBarsMost + kSignalMost - 1) / kSignalMost, 1, kBarsMost);
}

}

InstallerWifi *InstallerWifi::create(QQmlEngine *, QJSEngine *)
{
    static InstallerWifi *wifi = new InstallerWifi(QCoreApplication::instance());
    QJSEngine::setObjectOwnership(wifi, QJSEngine::CppOwnership);
    return wifi;
}

InstallerWifi::InstallerWifi(QObject *parent)
    : QObject(parent), m_present(!QDir(kWirelessDevices.toString()).isEmpty())
{
    m_again.setSingleShot(true);
    m_again.setInterval(kListEvery);
    connect(&m_again, &QTimer::timeout, this, &InstallerWifi::list);
}

void InstallerWifi::setWatching(bool watching)
{
    if (m_watching == watching)
        return;
    m_watching = watching;
    Q_EMIT watchingChanged();
    if (watching)
        list();
    else
        m_again.stop();
}

void InstallerWifi::startNmcli(QPointer<QProcess> &slot, const QStringList &arguments,
                               std::chrono::milliseconds limit, void (InstallerWifi::*ended)(int))
{
    auto *process = new QProcess(this);
    slot = process;
    connect(process, &QProcess::finished, this, [this, process, ended](int exitCode, QProcess::ExitStatus status) {
        (this->*ended)(status == QProcess::NormalExit ? exitCode : kStoppedExit);
        process->deleteLater();
    });
    connect(process, &QProcess::errorOccurred, this, [this, process, ended](QProcess::ProcessError error) {
        if (error != QProcess::FailedToStart)
            return;
        (this->*ended)(kStoppedExit);
        process->deleteLater();
    });
    QTimer::singleShot(limit, process, &QProcess::kill);
    process->start(kNmcli.toString(), arguments);
}

void InstallerWifi::list()
{
    if (m_lister || !m_present)
        return;
    startNmcli(m_lister, {u"-t"_s, u"-e"_s, u"yes"_s, u"-f"_s, u"IN-USE,SSID,SECURITY,SIGNAL"_s, u"device"_s,
                          u"wifi"_s, u"list"_s, u"--rescan"_s, u"auto"_s},
               kListLimit, &InstallerWifi::onListed);
}

void InstallerWifi::onListed(int exitCode)
{
    if (exitCode == 0 && m_lister) {
        QHash<QString, int> seen;
        QVariantList networks;
        QString connected;
        const QStringList lines = QString::fromUtf8(m_lister->readAllStandardOutput()).split(u'\n', Qt::SkipEmptyParts);
        for (const QString &line : lines) {
            const QStringList fields = splitTerse(line);
            if (fields.size() < kFields || fields.at(1).isEmpty())
                continue;
            const QString ssid = fields.at(1);
            const bool inUse = fields.at(0).trimmed() == u"*";
            const QVariantMap network{{u"ssid"_s, ssid},
                                      {u"secure"_s, !fields.at(2).trimmed().isEmpty() && fields.at(2).trimmed() != u"--"},
                                      {u"bars"_s, barsOf(fields.at(3).toInt())},
                                      {u"connected"_s, inUse}};
            if (inUse)
                connected = ssid;
            if (const auto at = seen.constFind(ssid); at != seen.cend()) {
                if (inUse)
                    networks[*at] = network;
                continue;
            }
            seen.insert(ssid, networks.size());
            networks.append(network);
        }
        m_networks = networks;
        m_connected = connected;
    }
    m_listed = true;
    Q_EMIT networksChanged();
    m_lister = nullptr;
    if (m_watching)
        m_again.start();
}

void InstallerWifi::join(const QString &ssid, const QString &password)
{
    if (m_joiner || ssid.isEmpty())
        return;
    setJoin(ssid, {});
    QStringList arguments{u"--wait"_s, QString::number(kJoinWaitSeconds)};
    if (!password.isEmpty())
        arguments.append(u"--ask"_s);
    arguments.append({u"device"_s, u"wifi"_s, u"connect"_s, ssid});
    startNmcli(m_joiner, arguments, kJoinLimit, &InstallerWifi::onJoined);
    if (!m_joiner)
        return;
    if (!password.isEmpty()) {
        QByteArray secret = password.toUtf8() + '\n';
        m_joiner->write(secret);
        secret.fill('\0');
    }
    m_joiner->closeWriteChannel();
}

void InstallerWifi::cancelJoin()
{
    if (!m_joiner)
        return;
    m_joinCancelled = true;
    m_joiner->kill();
}

void InstallerWifi::onJoined(int exitCode)
{
    m_joiner = nullptr;
    const bool cancelled = std::exchange(m_joinCancelled, false);
    setJoin({}, exitCode == 0 || cancelled ? QString()
                : exitCode == kNotFoundExit ? u"not_found"_s
                                            : u"join_failed"_s);
    list();
}

void InstallerWifi::setJoin(const QString &joining, const QString &failed)
{
    if (m_joining == joining && m_failed == failed)
        return;
    m_joining = joining;
    m_failed = failed;
    Q_EMIT joinChanged();
}
