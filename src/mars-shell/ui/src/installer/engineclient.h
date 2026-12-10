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
    Q_PROPERTY(bool ready READ ready NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap state READ state NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap machine READ machine NOTIFY machineChanged)
    Q_PROPERTY(QVariantMap plan READ plan NOTIFY planChanged)
    Q_PROPERTY(bool inControl READ inControl NOTIFY inControlChanged)
    Q_PROPERTY(QVariantMap failure READ failure NOTIFY failureChanged)
    Q_PROPERTY(QVariantMap strength READ strength NOTIFY strengthChanged)
    Q_PROPERTY(QVariantMap shrinkCheck READ shrinkCheck NOTIFY shrinkCheckChanged)
    Q_PROPERTY(QVariantMap unfinished READ unfinished NOTIFY unfinishedChanged)
    Q_PROPERTY(QString recoveryKey READ recoveryKey NOTIFY recoveryKeyChanged)
public:
    static EngineClient *instance();
    static EngineClient *create(QQmlEngine *, QJSEngine *engine);

    void start(const QString &socketPath);

    bool connected() const { return m_connected; }
    bool ready() const { return m_ready; }
    QVariantMap state() const { return m_state; }
    QVariantMap machine() const { return m_machine; }
    QVariantMap plan() const { return m_plan; }
    bool inControl() const { return m_inControl; }
    QVariantMap failure() const { return m_failure; }
    QVariantMap strength() const { return m_strength; }
    QVariantMap shrinkCheck() const { return m_shrinkCheck; }
    QVariantMap unfinished() const { return m_unfinished; }
    QString recoveryKey() const { return m_recoveryKey; }

    Q_INVOKABLE double send(const QString &type, const QVariantMap &args, const QJSValue &onReply);
    Q_INVOKABLE void forgetFailure();
    Q_INVOKABLE void forgetRecoveryKey();

Q_SIGNALS:
    void connectedChanged();
    void stateChanged();
    void machineChanged();
    void planChanged();
    void inControlChanged();
    void failureChanged();
    void strengthChanged();
    void shrinkCheckChanged();
    void unfinishedChanged();
    void recoveryKeyChanged();

private:
    explicit EngineClient(QObject *parent = nullptr);
    void connectNow();
    void onConnected();
    void onDisconnected();
    void onReadable();
    void receive(const QVariantMap &message);
    void applyState(const QVariantMap &message, bool whole);
    void answer(const QVariantMap &message);
    void failPending();
    void setControl(bool yours);
    void write(const QVariantMap &message);
    void setMap(QVariantMap &member, const QVariantMap &value, void (EngineClient::*changed)());

    QLocalSocket m_socket;
    QString m_path;
    QTimer m_retry;
    std::chrono::milliseconds m_retryAfter;
    QPointer<QJSEngine> m_jsEngine;
    QHash<quint64, QJSValue> m_pending;
    quint64 m_nextId = 1;
    bool m_connected = false;
    bool m_ready = false;
    bool m_inControl = false;
    QVariantMap m_state, m_machine, m_plan, m_failure, m_strength, m_shrinkCheck, m_unfinished;
    QString m_recoveryKey;
};
