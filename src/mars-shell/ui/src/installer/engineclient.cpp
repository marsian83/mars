#include "engineclient.h"

#include <QCoreApplication>
#include <QElapsedTimer>
#include <QJSEngine>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonParseError>
#include <algorithm>
#include <cstdio>
#include <utility>

#include "core/patch.h"

using namespace Qt::StringLiterals;

namespace {

constexpr int kProtocolVersion = 2;
constexpr QStringView kRole = u"gui";
constexpr std::chrono::milliseconds kFirstRetry{50};
constexpr std::chrono::milliseconds kLongestRetry{1000};
constexpr std::chrono::milliseconds kLongestReadTurn{8};
constexpr qint64 kLongestLineBytes = 16 * 1024 * 1024;
constexpr QLatin1StringView kRepliesWithData[] = {QLatin1StringView("passphrase_strength"),
                                                  QLatin1StringView("suggested_names")};

void engineLog(const QString &message)
{
    std::fprintf(stderr, "mars-installer: %s\n", qPrintable(message));
}

QVariantMap gone()
{
    return {{u"t"_s, u"reply"_s}, {u"refused"_s, QVariantMap{{u"code"_s, u"disconnected"_s}}}};
}

bool carriesReplyData(const QString &type)
{
    return std::any_of(std::begin(kRepliesWithData), std::end(kRepliesWithData),
                       [&type](QLatin1StringView kind) { return type == kind; });
}

}

EngineClient *EngineClient::instance()
{
    static EngineClient *client = new EngineClient(QCoreApplication::instance());
    return client;
}

EngineClient *EngineClient::create(QQmlEngine *, QJSEngine *engine)
{
    QJSEngine::setObjectOwnership(instance(), QJSEngine::CppOwnership);
    instance()->m_jsEngine = engine;
    return instance();
}

EngineClient::EngineClient(QObject *parent) : QObject(parent), m_retryAfter(kFirstRetry)
{
    m_retry.setSingleShot(true);
    connect(&m_retry, &QTimer::timeout, this, &EngineClient::connectNow);
    connect(&m_socket, &QLocalSocket::connected, this, &EngineClient::onConnected);
    connect(&m_socket, &QLocalSocket::stateChanged, this, [this](QLocalSocket::LocalSocketState s) {
        if (s == QLocalSocket::UnconnectedState)
            QMetaObject::invokeMethod(this, &EngineClient::onDisconnected, Qt::QueuedConnection);
    });
    connect(&m_socket, &QLocalSocket::readyRead, this, &EngineClient::onReadable);
}

void EngineClient::start(const QString &socketPath)
{
    m_path = socketPath;
    connectNow();
}

void EngineClient::connectNow()
{
    if (m_socket.state() != QLocalSocket::UnconnectedState || !m_refusedHello.isEmpty())
        return;
    m_socket.connectToServer(m_path);
}

void EngineClient::onConnected()
{
    m_retryAfter = kFirstRetry;
    m_helloId = m_nextId++;
    write({{u"t"_s, u"hello"_s},
           {u"id"_s, m_helloId},
           {u"proto"_s, kProtocolVersion},
           {u"role"_s, kRole.toString()}});
    m_connected = true;
    Q_EMIT connectedChanged();
    engineLog(u"connected to "_s + m_path);
}

void EngineClient::onDisconnected()
{
    if (m_retry.isActive() || m_socket.state() != QLocalSocket::UnconnectedState)
        return;
    if (m_connected) {
        m_connected = false;
        Q_EMIT connectedChanged();
        engineLog(u"the engine went away; reconnecting"_s);
    }
    failPending();
    forgetSession();
    if (!m_refusedHello.isEmpty())
        return;
    m_retry.start(m_retryAfter);
    m_retryAfter = std::min(m_retryAfter * 2, kLongestRetry);
}

void EngineClient::onReadable()
{
    QElapsedTimer turn;
    turn.start();
    while (m_socket.canReadLine()) {
        if (turn.elapsed() > kLongestReadTurn.count()) {
            QTimer::singleShot(0, this, &EngineClient::onReadable);
            return;
        }
        QByteArray line = m_socket.readLine(kLongestLineBytes);
        QJsonParseError error;
        const QJsonDocument document = QJsonDocument::fromJson(line, &error);
        line.fill('\0');
        if (!document.isObject()) {
            engineLog(u"not a message: "_s + error.errorString());
            continue;
        }
        receive(document.object().toVariantMap());
    }
    if (m_socket.bytesAvailable() > kLongestLineBytes) {
        engineLog(u"a line over 16 MiB: closing"_s);
        m_socket.abort();
    }
}

void EngineClient::receive(const QVariantMap &message)
{
    const QString type = message.value(u"t"_s).toString();
    if (carriesReplyData(type))
        m_replyData.insert(message.value(u"id"_s).toULongLong(), message);
    else if (type == u"state")
        applyState(message.value(u"state"_s).toMap(), true);
    else if (type == u"state_patch")
        applyState(message.value(u"patch"_s).toMap(), false);
    else if (type == u"reply")
        answer(message);
    else if (type == u"control")
        setControl(message.value(u"yours"_s).toBool() ? Control::Yours : Control::Elsewhere);
    else if (type == u"plan")
        setMap(m_plan, message, &EngineClient::planChanged);
    else if (type == u"scan")
        setMap(m_machine, message.value(u"machine"_s).toMap(), &EngineClient::machineChanged);
    else if (type == u"unfinished")
        setMap(m_unfinished, message, &EngineClient::unfinishedChanged);
    else if (type == u"catalog")
        setMap(m_catalog, message, &EngineClient::catalogChanged);
    else if (type == u"log_targets") {
        m_logTargets = message.value(u"targets"_s).toList();
        Q_EMIT logTargetsChanged();
    } else if (type == u"recovery_key") {
        m_recoveryKey = message.value(u"key"_s).toString();
        Q_EMIT recoveryKeyChanged();
    }
}

void EngineClient::applyState(const QVariantMap &message, bool whole)
{
    QVariant merged = whole ? QVariant(QVariantMap()) : QVariant(m_state);
    patch::merge(merged, message);
    m_state = merged.toMap();
    Q_EMIT stateChanged();
}

void EngineClient::answer(const QVariantMap &message)
{
    const quint64 id = message.value(u"id"_s).toULongLong();
    if (id == m_helloId) {
        greeted(message);
        return;
    }
    QVariantMap reply = message;
    if (const QVariantMap data = m_replyData.take(id); !data.isEmpty())
        reply.insert(u"data"_s, data);
    QJSValue callback = m_pending.take(id);
    if (!callback.isCallable() || !m_jsEngine)
        return;
    callback.call({QJSValue(!message.contains(u"refused"_s)), m_jsEngine->toScriptValue(reply)});
}

void EngineClient::greeted(const QVariantMap &reply)
{
    const QVariantMap refused = reply.value(u"refused"_s).toMap();
    if (refused.isEmpty())
        return;
    engineLog(u"the engine refused hello: "_s + refused.value(u"code"_s).toString());
    m_refusedHello = refused;
    Q_EMIT refusedHelloChanged();
    m_socket.abort();
}

void EngineClient::failPending()
{
    const auto pending = std::exchange(m_pending, {});
    m_replyData.clear();
    if (!m_jsEngine)
        return;
    for (QJSValue callback : pending)
        if (callback.isCallable())
            callback.call({QJSValue(false), m_jsEngine->toScriptValue(gone())});
}

void EngineClient::forgetSession()
{
    setControl(Control::Unknown);
    setMap(m_state, {}, &EngineClient::stateChanged);
    setMap(m_machine, {}, &EngineClient::machineChanged);
    setMap(m_plan, {}, &EngineClient::planChanged);
    setMap(m_unfinished, {}, &EngineClient::unfinishedChanged);
    setMap(m_catalog, {}, &EngineClient::catalogChanged);
    if (!m_logTargets.isEmpty()) {
        m_logTargets.clear();
        Q_EMIT logTargetsChanged();
    }
    forgetRecoveryKey();
}

double EngineClient::send(const QString &type, const QVariantMap &args, const QJSValue &onReply)
{
    const quint64 id = m_nextId++;
    QVariantMap message = args;
    message.insert(u"t"_s, type);
    message.insert(u"id"_s, id);
    if (m_socket.state() != QLocalSocket::ConnectedState) {
        if (onReply.isCallable() && m_jsEngine) {
            QJSValue callback = onReply;
            QTimer::singleShot(0, this, [this, callback]() mutable {
                if (m_jsEngine)
                    callback.call({QJSValue(false), m_jsEngine->toScriptValue(gone())});
            });
        }
        return static_cast<double>(id);
    }
    if (onReply.isCallable())
        m_pending.insert(id, onReply);
    write(message);
    return static_cast<double>(id);
}

void EngineClient::setControl(Control control)
{
    if (m_control == control)
        return;
    m_control = control;
    Q_EMIT controlChanged();
}

void EngineClient::forgetRecoveryKey()
{
    if (m_recoveryKey.isEmpty())
        return;
    m_recoveryKey.fill(QChar(u'\0'));
    m_recoveryKey.clear();
    Q_EMIT recoveryKeyChanged();
}

void EngineClient::write(const QVariantMap &message)
{
    QByteArray line =
        QJsonDocument(QJsonObject::fromVariantMap(message)).toJson(QJsonDocument::Compact);
    line += '\n';
    m_socket.write(line);
    line.fill('\0');
}

void EngineClient::setMap(QVariantMap &member, const QVariantMap &value,
                          void (EngineClient::*changed)())
{
    if (member == value)
        return;
    member = value;
    Q_EMIT(this->*changed)();
}
