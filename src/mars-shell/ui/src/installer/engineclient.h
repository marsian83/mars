#pragma once

#include <QHash>
#include <QJSValue>
#include <QLocalSocket>
#include <QObject>
#include <QPointer>
#include <QTimer>
#include <QVariant>
#include <QtQml/qqmlregistration.h>
#include <chrono>

class QJSEngine;
class QQmlEngine;

class EngineClient : public QObject
{
    Q_OBJECT
    QML_NAMED_ELEMENT(Engine)
    QML_SINGLETON
    Q_PROPERTY(bool connected READ connected NOTIFY connectedChanged)
    Q_PROPERTY(QVariantMap refusedHello READ refusedHello NOTIFY refusedHelloChanged)
    Q_PROPERTY(bool inControl READ inControl NOTIFY controlChanged)
    Q_PROPERTY(bool elsewhere READ elsewhere NOTIFY controlChanged)
    Q_PROPERTY(QVariantMap state READ state NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap machine READ machine NOTIFY machineChanged)
    Q_PROPERTY(QVariantMap plan READ plan NOTIFY planChanged)
    Q_PROPERTY(QVariantMap unfinished READ unfinished NOTIFY unfinishedChanged)
    Q_PROPERTY(QVariantMap catalog READ catalog NOTIFY catalogChanged)
    Q_PROPERTY(QVariantList logTargets READ logTargets NOTIFY logTargetsChanged)
    Q_PROPERTY(QString recoveryKey READ recoveryKey NOTIFY recoveryKeyChanged)
public:
    static EngineClient *instance();
    static EngineClient *create(QQmlEngine *, QJSEngine *engine);

    void start(const QString &socketPath);

    bool connected() const { return m_connected; }
    QVariantMap refusedHello() const { return m_refusedHello; }
    bool inControl() const { return m_control == Control::Yours; }
    bool elsewhere() const { return m_control == Control::Elsewhere; }
    QVariantMap state() const { return m_state; }
    QVariantMap machine() const { return m_machine; }
    QVariantMap plan() const { return m_plan; }
    QVariantMap unfinished() const { return m_unfinished; }
    QVariantMap catalog() const { return m_catalog; }
    QVariantList logTargets() const { return m_logTargets; }
    QString recoveryKey() const { return m_recoveryKey; }

    Q_INVOKABLE double send(const QString &type, const QVariantMap &args, const QJSValue &onReply);
    Q_INVOKABLE void forgetRecoveryKey();

Q_SIGNALS:
    void connectedChanged();
    void refusedHelloChanged();
    void controlChanged();
    void stateChanged();
    void machineChanged();
    void planChanged();
    void unfinishedChanged();
    void catalogChanged();
    void logTargetsChanged();
    void recoveryKeyChanged();

private:
    enum class Control { Unknown, Yours, Elsewhere };

    explicit EngineClient(QObject *parent = nullptr);
    void connectNow();
    void onConnected();
    void onDisconnected();
    void onReadable();
    void receive(const QVariantMap &message);
    void applyState(const QVariantMap &message, bool whole);
    void answer(const QVariantMap &message);
    void greeted(const QVariantMap &reply);
    void failPending();
    void forgetSession();
    void setControl(Control control);
    void write(const QVariantMap &message);
    void setMap(QVariantMap &member, const QVariantMap &value, void (EngineClient::*changed)());

    QLocalSocket m_socket;
    QString m_path;
    QTimer m_retry;
    std::chrono::milliseconds m_retryAfter;
    QPointer<QJSEngine> m_jsEngine;
    QHash<quint64, QJSValue> m_pending;
    QHash<quint64, QVariantMap> m_replyData;
    quint64 m_nextId = 1;
    quint64 m_helloId = 0;
    bool m_connected = false;
    Control m_control = Control::Unknown;
    QVariantMap m_refusedHello;
    QVariantMap m_state, m_machine, m_plan, m_unfinished, m_catalog;
    QVariantList m_logTargets;
    QString m_recoveryKey;
};
