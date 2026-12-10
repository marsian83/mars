#include "wifi.h"

#include <QCoreApplication>
#include <QHash>
#include <QJSEngine>
#include <algorithm>
#include <chrono>

using namespace Qt::StringLiterals;

namespace {

constexpr QStringView kNmcli = u"nmcli";
constexpr std::chrono::milliseconds kListEvery{10000};
constexpr int kJoinWaitSeconds = 30;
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

InstallerWifi::InstallerWifi(QObject *parent) : QObject(parent)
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

void InstallerWifi::list()
{
    if (m_lister)
        return;
    auto *process = new QProcess(this);
    m_lister = process;
    connect(process, &QProcess::finished, this, [this, process](int exitCode) {
        onListed(exitCode);
        process->deleteLater();
    });
    connect(process, &QProcess::errorOccurred, this, [this, process](QProcess::ProcessError error) {
        if (error != QProcess::FailedToStart)
            return;
        onListed(-1);
        process->deleteLater();
    });
    process->start(kNmcli.toString(), {u"-t"_s, u"-e"_s, u"yes"_s, u"-f"_s, u"IN-USE,SSID,SECURITY,SIGNAL"_s,
                                       u"device"_s, u"wifi"_s, u"list"_s, u"--rescan"_s, u"auto"_s});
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
    auto *process = new QProcess(this);
    m_joiner = process;
    setJoin(ssid, {});
    connect(process, &QProcess::finished, this, [this, process](int exitCode) {
        onJoined(exitCode);
        process->deleteLater();
    });
    connect(process, &QProcess::errorOccurred, this, [this, process](QProcess::ProcessError error) {
        if (error != QProcess::FailedToStart)
            return;
        onJoined(-1);
        process->deleteLater();
    });
    QStringList arguments{u"--wait"_s, QString::number(kJoinWaitSeconds)};
    if (!password.isEmpty())
        arguments.append(u"--ask"_s);
    arguments.append({u"device"_s, u"wifi"_s, u"connect"_s, ssid});
    process->start(kNmcli.toString(), arguments);
    if (!password.isEmpty()) {
        QByteArray secret = password.toUtf8() + '\n';
        process->write(secret);
        secret.fill('\0');
    }
    process->closeWriteChannel();
}

void InstallerWifi::onJoined(int exitCode)
{
    m_joiner = nullptr;
    setJoin({}, exitCode == 0 ? QString() : exitCode == kNotFoundExit ? u"not_found"_s : u"join_failed"_s);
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
