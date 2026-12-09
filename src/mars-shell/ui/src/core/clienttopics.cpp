#include "client.h"

#include "clientlog.h"
#include "patch.h"

using namespace Qt::StringLiterals;

namespace {

TopicData::Kind kindNamed(const QString &kind)
{
    if (kind == u"state")
        return TopicData::State;
    if (kind == u"list")
        return TopicData::List;
    if (kind == u"stream")
        return TopicData::Stream;
    if (kind == u"events")
        return TopicData::Events;
    return TopicData::Unknown;
}

QString familyOf(const QString &topic)
{
    const int slash = topic.indexOf(u'/');
    return slash > 0 ? topic.left(slash) + u"/*"_s : QString();
}

}

TopicData::TopicData(const QString &n, QObject *parent)
    : QObject(parent)
    , name(n)
    , rows(new RowModel(this))
{
}

void CoreClient::applyTopicMessage(const QString &type, const QVariantMap &message)
{
    TopicData *topic = m_topics.value(message.value(u"topic"_s).toString());
    if (!topic || !topic->subscribed)
        return;
    if (type == u"snap") {
        applySnapshot(topic, message);
        return;
    }
    if (type == u"rows") {
        appendSnapshotRows(topic, message);
        return;
    }
    if (type == u"val") {
        topic->kind = TopicData::Stream;
        topic->value = message.value(u"data"_s);
        topic->ready = true;
        Q_EMIT topic->changed();
        return;
    }
    const qint64 seq = message.value(u"seq"_s).toLongLong();
    if (topic->seq < 0 || topic->partsDue || seq != topic->seq + 1) {
        resync(topic);
        return;
    }
    topic->seq = seq;
    applyPatch(topic, type, message);
}

void CoreClient::applyPatch(TopicData *topic, const QString &type, const QVariantMap &message)
{
    if (type == u"set") {
        QVariant whole = topic->state;
        patch::merge(whole, message.value(u"data"_s));
        topic->state = whole.toMap();
        Q_EMIT topic->changed();
        return;
    }
    for (const QVariant &op : message.value(u"ops"_s).toList()) {
        if (!topic->rows->apply(op.toMap())) {
            resync(topic);
            return;
        }
    }
}

void CoreClient::applySnapshot(TopicData *topic, const QVariantMap &message)
{
    if (message.contains(u"seq"_s))
        topic->seq = message.value(u"seq"_s).toLongLong();
    const QVariant data = message.value(u"data"_s);
    const bool more = message.value(u"more"_s).toBool();
    topic->partsDue = more;
    topic->heldRows.reset();
    if (topic->kind == TopicData::Unknown)
        topic->kind =
            data.typeId() == QMetaType::QVariantList ? TopicData::List : TopicData::State;
    if (more && topic->ready && topic->kind == TopicData::List) {
        topic->heldRows = data.toList();
        return;
    }
    switch (topic->kind) {
    case TopicData::List:
        topic->rows->reset(data.toList());
        break;
    case TopicData::Stream:
        topic->value = data;
        break;
    default:
        topic->state = data.toMap();
        break;
    }
    topic->ready = message.value(u"ready"_s, true).toBool() && !more;
    Q_EMIT topic->changed();
}

void CoreClient::appendSnapshotRows(TopicData *topic, const QVariantMap &message)
{
    if (topic->seq < 0)
        return;
    if (!topic->partsDue || topic->kind != TopicData::List
        || message.value(u"seq"_s).toLongLong() != topic->seq) {
        resync(topic);
        return;
    }
    const bool last = !message.value(u"more"_s).toBool();
    if (topic->heldRows) {
        topic->heldRows->append(message.value(u"data"_s).toList());
        if (!last)
            return;
        topic->rows->reset(*topic->heldRows);
        topic->heldRows.reset();
    } else {
        const QVariantMap append{{u"op"_s, u"insert"_s},
                                 {u"at"_s, topic->rows->rowCount()},
                                 {u"rows"_s, message.value(u"data"_s)}};
        if (!topic->rows->apply(append)) {
            resync(topic);
            return;
        }
    }
    if (last) {
        topic->partsDue = false;
        topic->ready = true;
        Q_EMIT topic->changed();
    }
}

void CoreClient::resync(TopicData *topic)
{
    coreLog(u"resync "_s + topic->name);
    topic->seq = -1;
    topic->partsDue = false;
    topic->heldRows.reset();
    write({{u"t"_s, u"resync"_s}, {u"topic"_s, topic->name}});
}

QStringList CoreClient::catalog() const
{
    return m_kinds.keys();
}

bool CoreClient::knows(const QString &topic) const
{
    if (m_kinds.contains(topic))
        return true;
    const QString family = familyOf(topic);
    return !family.isEmpty() && m_kinds.contains(family);
}

TopicData::Kind CoreClient::catalogKind(const QString &topic) const
{
    const QString family = familyOf(topic);
    return kindNamed(m_kinds.value(family.isEmpty() ? topic : family));
}

TopicData *CoreClient::acquire(const QString &name)
{
    TopicData *topic = m_topics.value(name);
    if (!topic) {
        topic = new TopicData(name, this);
        topic->kind = catalogKind(name);
        m_topics.insert(name, topic);
    }
    if (topic->refs++ == 0) {
        m_toUnsubscribe.remove(name);
        if (!topic->subscribed)
            m_toSubscribe.insert(name);
        m_subscribeTimer.start();
    }
    return topic;
}

void CoreClient::release(TopicData *topic)
{
    if (!topic || --topic->refs > 0)
        return;
    m_toSubscribe.remove(topic->name);
    if (topic->subscribed)
        m_toUnsubscribe.insert(topic->name);
    m_subscribeTimer.start();
}

void CoreClient::flushSubscriptions()
{
    if (!m_welcomed)
        return;
    unsubscribePending();
    subscribePending();
}

void CoreClient::unsubscribePending()
{
    if (m_toUnsubscribe.isEmpty())
        return;
    const QStringList names(m_toUnsubscribe.begin(), m_toUnsubscribe.end());
    write({{u"t"_s, u"unsub"_s}, {u"topics"_s, names}});
    for (const QString &name : names) {
        TopicData *topic = m_topics.take(name);
        if (!topic)
            continue;
        if (topic->refs > 0)
            m_topics.insert(name, topic);
        else
            topic->deleteLater();
    }
    m_toUnsubscribe.clear();
}

void CoreClient::subscribePending()
{
    if (m_toSubscribe.isEmpty())
        return;
    QStringList names;
    for (const QString &name : std::as_const(m_toSubscribe)) {
        TopicData *topic = m_topics.value(name);
        if (!topic || topic->refs <= 0)
            continue;
        if (!knows(name))
            coreLog(u"core has no topic "_s + name + u" (yet)"_s);
        topic->subscribed = true;
        topic->seq = -1;
        if (const TopicData::Kind kind = catalogKind(name); kind != TopicData::Unknown)
            topic->kind = kind;
        names.append(name);
    }
    m_toSubscribe.clear();
    if (names.isEmpty())
        return;
    const QString id = u"s"_s + QString::number(m_nextId++);
    write({{u"t"_s, u"sub"_s}, {u"id"_s, id}, {u"topics"_s, names}});
}
