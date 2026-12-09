#pragma once

#include <QHash>
#include <QLocalSocket>
#include <QObject>
#include <QPointer>
#include <QSet>
#include <QTimer>
#include <QVariant>
#include <QtQml/qqmlregistration.h>
#include <chrono>
#include <functional>
#include <optional>

#include "rowmodel.h"

class TopicData : public QObject
{
    Q_OBJECT
public:
    enum Kind { Unknown, State, List, Stream, Events };
    TopicData(const QString &name, QObject *parent);

    QString name;
    Kind kind = Unknown;
    bool ready = false;
    bool subscribed = false;
    qint64 seq = -1;
    bool partsDue = false;
    std::optional<QVariantList> heldRows;
    int refs = 0;
    QVariantMap state;
    QVariant value;
    RowModel *rows;

Q_SIGNALS:
    void changed();
    void event(const QString &name, const QVariant &data);
};

class CoreClient : public QObject
{
    Q_OBJECT
public:
    using Reply = std::function<void(bool ok, const QVariant &data)>;

    static CoreClient *instance();

    void start(const QString &socketPath, const QString &role);

    bool connected() const { return m_welcomed; }
    bool stale() const { return m_stale; }
    QString session() const { return m_session; }
    QString profile() const { return m_profile; }
    QStringList catalog() const;
    bool knows(const QString &topic) const;

    void call(const QString &verb, const QVariantMap &args, const Reply &onReply);
    void send(const QString &verb, const QVariantMap &args);
    void setShown(const QStringList &surfaces);

    TopicData *acquire(const QString &name);
    void release(TopicData *topic);

Q_SIGNALS:
    void connectedChanged();
    void staleChanged();
    void event(const QString &name, const QVariant &data);

private:
    explicit CoreClient(QObject *parent = nullptr);
    void connectNow();
    void onConnected();
    void onDisconnected();
    void onReadable();
    void receive(const QVariantMap &message);
    void welcomed(const QVariantMap &welcome);
    void applyTopicMessage(const QString &type, const QVariantMap &message);
    void applyPatch(TopicData *topic, const QString &type, const QVariantMap &message);
    void applySnapshot(TopicData *topic, const QVariantMap &message);
    void appendSnapshotRows(TopicData *topic, const QVariantMap &message);
    void deliverEvent(const QVariantMap &message);
    void deliverReply(const QString &type, const QVariantMap &message);
    void obeyBye(const QVariantMap &message);
    void write(const QVariantMap &message);
    void sendShown();
    void flushSubscriptions();
    void unsubscribePending();
    void subscribePending();
    void resync(TopicData *topic);
    void failPending(const QString &code, const QString &message);
    void reply(const QString &id, bool ok, const QVariant &data);
    TopicData::Kind catalogKind(const QString &topic) const;

    QLocalSocket m_socket;
    QString m_path, m_role;
    QTimer m_retry, m_staleTimer, m_subscribeTimer;
    std::chrono::milliseconds m_retryAfter;
    bool m_welcomed = false, m_stale = false;
    QString m_session, m_profile;
    QHash<QString, QString> m_kinds;
    QHash<QString, TopicData *> m_topics;
    QSet<QString> m_toSubscribe, m_toUnsubscribe;
    QHash<QString, Reply> m_pending;
    QHash<QString, QString> m_pendingVerb;
    quint64 m_nextId = 1;
    QStringList m_shown;
    bool m_shownSent = false;
};
