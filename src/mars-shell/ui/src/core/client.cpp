#include "client.h"

#include <QCoreApplication>
#include <QElapsedTimer>
#include <QJsonDocument>
#include <QJsonObject>
#include <unistd.h>

#include "clientlog.h"

using namespace Qt::StringLiterals;
using std::chrono::milliseconds;

namespace {

constexpr int kProtocolVersion = 1;
constexpr qint64 kLongestLineBytes = 16 << 20;
constexpr milliseconds kStaleAfter{1000};
constexpr milliseconds kLongestReadTurn{8};
constexpr milliseconds kFirstRetry{50};
constexpr milliseconds kLongestRetry{1000};
constexpr int kExitOtherProtocol = 3;
constexpr QStringView kShellRole = u"ui";

}

CoreClient *CoreClient::instance()
{
    static CoreClient *client = new CoreClient(QCoreApplication::instance());
    return client;
}

CoreClient::CoreClient(QObject *parent)
    : QObject(parent)
    , m_retryAfter(kFirstRetry)
{
    m_retry.setSingleShot(true);
    connect(&m_retry, &QTimer::timeout, this, &CoreClient::connectNow);
    m_staleTimer.setSingleShot(true);
    m_staleTimer.setInterval(kStaleAfter);
    connect(&m_staleTimer, &QTimer::timeout, this, [this] {
        if (!m_welcomed && !m_stale) {
            m_stale = true;
            Q_EMIT staleChanged();
        }
    });
    m_subscribeTimer.setSingleShot(true);
    m_subscribeTimer.setInterval(0);
    connect(&m_subscribeTimer, &QTimer::timeout, this, &CoreClient::flushSubscriptions);
    connect(&m_socket, &QLocalSocket::connected, this, &CoreClient::onConnected);
    connect(&m_socket, &QLocalSocket::stateChanged, this, [this](QLocalSocket::LocalSocketState s) {
        if (s == QLocalSocket::UnconnectedState)
            QMetaObject::invokeMethod(this, &CoreClient::onDisconnected, Qt::QueuedConnection);
    });
    connect(&m_socket, &QLocalSocket::readyRead, this, &CoreClient::onReadable);
    m_socket.setReadBufferSize(0);
}

void CoreClient::start(const QString &socketPath, const QString &role)
{
    m_path = socketPath;
    m_role = role;
    m_staleTimer.start();
    connectNow();
}

void CoreClient::connectNow()
{
    if (m_socket.state() != QLocalSocket::UnconnectedState)
        return;
    m_socket.connectToServer(m_path);
}

void CoreClient::onConnected()
{
    m_retryAfter = kFirstRetry;
    write({{u"t"_s, u"hello"_s},
           {u"proto"_s, kProtocolVersion},
           {u"role"_s, m_role},
           {u"build"_s, QStringLiteral(MARS_UI_BUILD)},
           {u"pid"_s, qint64(::getpid())}});
}

void CoreClient::onDisconnected()
{
    if (m_retry.isActive() || m_socket.state() != QLocalSocket::UnconnectedState)
        return;
    const bool wasWelcomed = m_welcomed;
    m_welcomed = false;
    m_shownSent = false;
    for (TopicData *topic : std::as_const(m_topics)) {
        topic->subscribed = false;
        topic->seq = -1;
    }
    m_toUnsubscribe.clear();
    failPending(u"disconnected"_s, u"the link to core dropped"_s);
    if (wasWelcomed) {
        coreLog(u"disconnected; reconnecting"_s);
        Q_EMIT connectedChanged();
        m_staleTimer.start();
    }
    m_retry.start(m_retryAfter);
    m_retryAfter = std::min(m_retryAfter * 2, kLongestRetry);
}

void CoreClient::write(const QVariantMap &message)
{
    if (m_socket.state() != QLocalSocket::ConnectedState)
        return;
    QByteArray line =
        QJsonDocument(QJsonObject::fromVariantMap(message)).toJson(QJsonDocument::Compact);
    line += '\n';
    m_socket.write(line);
}

void CoreClient::onReadable()
{
    QElapsedTimer turn;
    turn.start();
    while (m_socket.canReadLine()) {
        if (turn.elapsed() > kLongestReadTurn.count()) {
            QTimer::singleShot(0, this, &CoreClient::onReadable);
            return;
        }
        const QByteArray line = m_socket.readLine(kLongestLineBytes);
        if (!line.endsWith('\n')) {
            coreLog(u"a line over 16 MiB: closing"_s);
            m_socket.abort();
            return;
        }
        QJsonParseError error;
        const QJsonDocument document = QJsonDocument::fromJson(line, &error);
        if (!document.isObject()) {
            coreLog(u"not a message: "_s + error.errorString());
            continue;
        }
        receive(document.object().toVariantMap());
        if (m_socket.state() != QLocalSocket::ConnectedState)
            return;
    }
    if (m_socket.bytesAvailable() > kLongestLineBytes) {
        coreLog(u"a line over 16 MiB: closing"_s);
        m_socket.abort();
    }
}

void CoreClient::receive(const QVariantMap &message)
{
    const QString type = message.value(u"t"_s).toString();
    if (type == u"welcome")
        welcomed(message);
    else if (type == u"snap" || type == u"rows" || type == u"set" || type == u"list"
             || type == u"val")
        applyTopicMessage(type, message);
    else if (type == u"ev")
        deliverEvent(message);
    else if (type == u"ok" || type == u"err")
        deliverReply(type, message);
    else if (type == u"bye")
        obeyBye(message);
}

void CoreClient::welcomed(const QVariantMap &welcome)
{
    if (welcome.value(u"proto"_s).toInt() != kProtocolVersion) {
        coreLog(u"core speaks another protocol version; exiting (3)"_s);
        QCoreApplication::exit(kExitOtherProtocol);
        return;
    }
    const QString coreBuild = welcome.value(u"build"_s).toString();
    if (coreBuild != QStringLiteral(MARS_UI_BUILD))
        coreLog(u"core build %1, ui build %2 (same protocol: fine)"_s.arg(
            coreBuild, QStringLiteral(MARS_UI_BUILD)));
    m_kinds.clear();
    for (const QVariant &entry : welcome.value(u"topics"_s).toList()) {
        const QVariantMap topic = entry.toMap();
        m_kinds.insert(topic.value(u"name"_s).toString(), topic.value(u"kind"_s).toString());
    }
    const QString session = welcome.value(u"session"_s).toString();
    if (!m_session.isEmpty() && session != m_session)
        coreLog(u"core restarted (new session)"_s);
    m_session = session;
    m_profile = welcome.value(u"profile"_s).toString();
    m_welcomed = true;
    m_staleTimer.stop();
    for (TopicData *topic : std::as_const(m_topics))
        if (topic->refs > 0)
            m_toSubscribe.insert(topic->name);
    flushSubscriptions();
    sendShown();
    coreLog(u"connected to %1 (%2 profile)"_s.arg(m_path, m_profile));
    if (m_stale) {
        m_stale = false;
        Q_EMIT staleChanged();
    }
    Q_EMIT connectedChanged();
}

void CoreClient::deliverEvent(const QVariantMap &message)
{
    const QString name = message.value(u"ev"_s).toString();
    const QVariant data = message.value(u"data"_s);
    if (TopicData *channel = m_topics.value(message.value(u"channel"_s).toString()))
        Q_EMIT channel->event(name, data);
    Q_EMIT event(name, data);
}

void CoreClient::deliverReply(const QString &type, const QVariantMap &message)
{
    const QString id = message.value(u"id"_s).toString();
    if (type == u"ok") {
        reply(id, true, message.value(u"data"_s));
        return;
    }
    const QVariantMap error{{u"code"_s, message.value(u"code"_s)},
                            {u"msg"_s, message.value(u"msg"_s)},
                            {u"detail"_s, message.value(u"detail"_s)}};
    if (id.isEmpty() || !m_pending.contains(id))
        coreLog(u"err %1: %2"_s.arg(message.value(u"code"_s).toString(),
                                message.value(u"msg"_s).toString()));
    if (!id.isEmpty())
        reply(id, false, error);
}

void CoreClient::obeyBye(const QVariantMap &message)
{
    const QString why = message.value(u"why"_s).toString();
    coreLog(u"core said bye: "_s + why);
    if (why == u"proto")
        QCoreApplication::exit(kExitOtherProtocol);
    else if (why == u"replaced")
        QCoreApplication::exit(0);
}

void CoreClient::call(const QString &verb, const QVariantMap &args, const Reply &onReply)
{
    if (!m_welcomed) {
        if (onReply) {
            const QVariantMap error{{u"code"_s, u"disconnected"_s},
                                    {u"msg"_s, u"core is not connected"_s}};
            QMetaObject::invokeMethod(
                this, [onReply, error] { onReply(false, error); }, Qt::QueuedConnection);
        }
        coreLog(u"%1: not connected"_s.arg(verb));
        return;
    }
    const QString id = u"c"_s + QString::number(m_nextId++);
    m_pending.insert(id, onReply);
    m_pendingVerb.insert(id, verb);
    write({{u"t"_s, u"cmd"_s}, {u"id"_s, id}, {u"do"_s, verb}, {u"args"_s, args}});
}

void CoreClient::send(const QString &verb, const QVariantMap &args)
{
    if (!m_welcomed)
        return;
    write({{u"t"_s, u"cmd"_s}, {u"do"_s, verb}, {u"args"_s, args}});
}

void CoreClient::reply(const QString &id, bool ok, const QVariant &data)
{
    if (id.startsWith(u's'))
        return;
    const Reply callback = m_pending.take(id);
    const QString verb = m_pendingVerb.take(id);
    if (!ok) {
        const QVariantMap error = data.toMap();
        coreLog(u"%1: %2 (%3)"_s.arg(verb, error.value(u"code"_s).toString(),
                                 error.value(u"msg"_s).toString()));
    }
    if (callback)
        callback(ok, data);
}

void CoreClient::failPending(const QString &code, const QString &message)
{
    const auto pending = std::exchange(m_pending, {});
    m_pendingVerb.clear();
    const QVariantMap error{{u"code"_s, code}, {u"msg"_s, message}};
    for (const Reply &callback : pending)
        if (callback)
            callback(false, error);
}

void CoreClient::sendShown()
{
    if (m_role != kShellRole)
        return;
    write({{u"t"_s, u"cmd"_s},
           {u"do"_s, u"ui.shown"_s},
           {u"args"_s, QVariantMap{{u"surfaces"_s, m_shown}}}});
    m_shownSent = true;
}

void CoreClient::setShown(const QStringList &surfaces)
{
    QStringList sorted = surfaces;
    sorted.sort();
    sorted.removeDuplicates();
    if (sorted == m_shown && m_shownSent)
        return;
    m_shown = sorted;
    if (m_welcomed)
        sendShown();
}
