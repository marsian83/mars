#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalServer>
#include <QLocalSocket>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <memory>

#include "client.h"
#include "topic.h"

using namespace Qt::StringLiterals;

namespace {

QVariantMap row(const QString &id, const QString &label = {})
{
    return {{u"id"_s, id}, {u"label"_s, label}};
}

QVariantList rows(int from, int to)
{
    QVariantList out;
    for (int i = from; i < to; ++i)
        out.append(row(QString::number(i)));
    return out;
}

QStringList ids(const QVariantList &list)
{
    QStringList out;
    for (const QVariant &each : list)
        out.append(each.toMap().value(u"id"_s).toString());
    return out;
}

QVariantMap insert(int at, const QVariantList &added)
{
    return {{u"op"_s, u"insert"_s}, {u"at"_s, at}, {u"rows"_s, added}};
}

QVariantMap remove(int at)
{
    return {{u"op"_s, u"remove"_s}, {u"at"_s, at}};
}

QVariantMap update(int at, const QString &id, const QString &label)
{
    return {{u"op"_s, u"update"_s},
            {u"at"_s, at},
            {u"id"_s, id},
            {u"set"_s, QVariantMap{{u"label"_s, label}}}};
}

QVariantMap move(int from, int to)
{
    return {{u"op"_s, u"move"_s}, {u"from"_s, from}, {u"to"_s, to}};
}

class FakeCore
{
public:
    bool listen() { return folder.isValid() && server.listen(path()); }

    QString path() const { return folder.filePath(u"core"_s); }

    bool welcome()
    {
        if (!QTest::qWaitFor([&] { return server.hasPendingConnections(); }))
            return false;
        socket.reset(server.nextPendingConnection());
        if (next(u"hello"_s).isEmpty())
            return false;
        send({{u"t"_s, u"welcome"_s}, {u"proto"_s, 1}, {u"session"_s, u"check"_s}});
        return true;
    }

    QVariantMap next(const QString &type)
    {
        const bool came = QTest::qWaitFor([&] {
            while (socket->canReadLine())
                heard.append(QJsonDocument::fromJson(socket->readLine()).object().toVariantMap());
            return std::any_of(heard.cbegin(), heard.cend(), [&](const QVariantMap &message) {
                return message.value(u"t"_s) == type;
            });
        });
        while (came && !heard.isEmpty())
            if (const QVariantMap message = heard.takeFirst(); message.value(u"t"_s) == type)
                return message;
        return {};
    }

    void send(const QVariantMap &message)
    {
        socket->write(
            QJsonDocument(QJsonObject::fromVariantMap(message)).toJson(QJsonDocument::Compact) +
            '\n');
        socket->flush();
    }

    void drop()
    {
        socket->abort();
        heard.clear();
    }

private:
    QTemporaryDir folder;
    QLocalServer server;
    std::unique_ptr<QLocalSocket> socket;
    QList<QVariantMap> heard;
};

}

class TopicListCheck : public QObject
{
    Q_OBJECT
private Q_SLOTS:
    void initTestCase()
    {
        QVERIFY(core.listen());
        CoreClient::instance()->start(core.path(), u"ctl"_s);
        QVERIFY(core.welcome());
        marker = std::make_unique<Topic>();
        marker->setName(fence);
        marker->componentComplete();
        QVERIFY(!core.next(u"sub"_s).isEmpty());
    }

    void init()
    {
        name = u"things/"_s + QString::fromLatin1(QTest::currentTestFunction());
        seq = 0;
        topic = std::make_unique<Topic>();
        topic->setName(name);
        topic->componentComplete();
        QVERIFY(!core.next(u"sub"_s).isEmpty());
        announced = std::make_unique<QSignalSpy>(topic.get(), &Topic::listChanged);
        seen.clear();
        connect(topic.get(), &Topic::listChanged, this, [this] {
            latest = topic->list();
            seen.append(ids(latest));
        });
    }

    void cleanup()
    {
        announced.reset();
        topic.reset();
        QVERIFY(!core.next(u"unsub"_s).isEmpty());
    }

    void manyOpsInOneMessageAreAnnouncedOnceAndComplete()
    {
        snap(rows(0, 3));
        announced->clear();
        seen.clear();
        QVariantList ops;
        for (int i = 3; i < 300; ++i)
            ops.append(insert(i, rows(i, i + 1)));
        ops << remove(0) << update(0, u"1"_s, u"renamed"_s) << move(0, 298);
        patch(ops);
        QCOMPARE(announced->count(), 1);
        QStringList expected = ids(rows(2, 300));
        expected.append(u"1"_s);
        QCOMPARE(seen.constFirst(), expected);
        QCOMPARE(topic->list(), topic->rows()->all());
        QCOMPARE(topic->list().constLast().toMap().value(u"label"_s).toString(), u"renamed"_s);
    }

    void eachKindOfChangeIsAnnounced_data()
    {
        QTest::addColumn<QVariantMap>("op");
        QTest::addColumn<QStringList>("after");
        QTest::addColumn<QString>("secondLabel");
        QTest::newRow("insert") << insert(1, {row(u"new"_s)})
                                << QStringList{u"0"_s, u"new"_s, u"1"_s, u"2"_s} << QString();
        QTest::newRow("remove") << remove(1) << QStringList{u"0"_s, u"2"_s} << QString();
        QTest::newRow("update") << update(1, u"1"_s, u"new"_s)
                                << QStringList{u"0"_s, u"1"_s, u"2"_s} << u"new"_s;
        QTest::newRow("move") << move(0, 2) << QStringList{u"1"_s, u"2"_s, u"0"_s} << QString();
        QTest::newRow("reset") << QVariantMap{{u"op"_s, u"reset"_s}, {u"rows"_s, rows(7, 10)}}
                               << QStringList{u"7"_s, u"8"_s, u"9"_s} << QString();
        QTest::newRow("reset to nothing")
            << QVariantMap{{u"op"_s, u"reset"_s}, {u"rows"_s, QVariantList()}} << QStringList()
            << QString();
    }

    void eachKindOfChangeIsAnnounced()
    {
        QFETCH(QVariantMap, op);
        QFETCH(QStringList, after);
        QFETCH(QString, secondLabel);
        snap(rows(0, 3));
        announced->clear();
        seen.clear();
        patch({op});
        QCOMPARE(announced->count(), 1);
        QCOMPARE(seen.constFirst(), after);
        QCOMPARE(latest.value(1).toMap().value(u"label"_s).toString(), secondLabel);
    }

    void aMessageThatChangesNothingSaysNothing()
    {
        snap(rows(0, 3));
        announced->clear();
        patch({});
        patch({insert(0, {})});
        patch({move(1, 1)});
        QCOMPARE(announced->count(), 0);
    }

    void changesBeforeAnOpThatDoesNotFitAreAnnounced()
    {
        snap(rows(0, 3));
        announced->clear();
        seen.clear();
        patch({remove(0), remove(9)});
        QCOMPARE(announced->count(), 1);
        QCOMPARE(seen.constFirst(), QStringList({u"1"_s, u"2"_s}));
        QVERIFY(!core.next(u"resync"_s).isEmpty());
    }

    void partsOfAFirstListingAreAnnouncedAsTheyCome()
    {
        snap(rows(0, 2), true);
        QCOMPARE(announced->count(), 1);
        part(rows(2, 4), true);
        QCOMPARE(announced->count(), 2);
        part(rows(4, 6), false);
        QCOMPARE(announced->count(), 3);
        QCOMPARE(seen.constLast(), ids(rows(0, 6)));
        QVERIFY(topic->ready());
    }

    void aFreshListingOverAShownOneIsAnnouncedWhenWhole()
    {
        snap(rows(0, 3));
        announced->clear();
        seen.clear();
        snap(rows(10, 12), true);
        QCOMPARE(announced->count(), 0);
        part(rows(12, 14), false);
        QCOMPARE(announced->count(), 1);
        QCOMPARE(seen.constFirst(), ids(rows(10, 14)));
    }

    void aLostLinkKeepsTheRowsAndTheNextListingIsAnnounced()
    {
        snap(rows(0, 3));
        announced->clear();
        seen.clear();
        core.drop();
        QVERIFY(core.welcome());
        QVERIFY(!core.next(u"sub"_s).isEmpty());
        QCOMPARE(announced->count(), 0);
        QCOMPARE(ids(topic->list()), ids(rows(0, 3)));
        snap(rows(5, 7));
        QCOMPARE(announced->count(), 1);
        QCOMPARE(seen.constFirst(), ids(rows(5, 7)));
    }

    void anotherNameIsAnnouncedAndTheOldOneIsForgotten()
    {
        snap(rows(0, 3));
        announced->clear();
        seen.clear();
        topic->setName(QString());
        QCOMPARE(announced->count(), 1);
        QCOMPARE(seen.constFirst(), QStringList());
    }

    void aSecondReaderOfTheSameRowsHearsOnceToo()
    {
        Topic other;
        other.setName(name);
        other.componentComplete();
        QSignalSpy heard(&other, &Topic::listChanged);
        snap(rows(0, 3));
        heard.clear();
        announced->clear();
        patch({remove(0), remove(0)});
        QCOMPARE(heard.count(), 1);
        QCOMPARE(announced->count(), 1);
    }

    void aHandlerMayRenameTheTopic()
    {
        snap(rows(0, 3));
        announced->clear();
        seen.clear();
        connect(
            topic.get(), &Topic::listChanged, this, [this] { topic->setName(name + u"/new"_s); },
            Qt::SingleShotConnection);
        patch({remove(0)});
        QCOMPARE(announced->count(), 2);
        QCOMPARE(seen.constLast(), QStringList());
        QVERIFY(!core.next(u"unsub"_s).isEmpty());
    }

    void aHandlerMayDestroyTheTopic()
    {
        snap(rows(0, 3));
        announced->clear();
        connect(topic.get(), &Topic::listChanged, this, [this] { topic.reset(); });
        patch({remove(0)});
        QVERIFY(!topic);
        QCOMPARE(announced->count(), 1);
    }

    void aNameChangeInTheMiddleOfAMessageDropsTheOldChange()
    {
        const QString first = name;
        Topic other;
        other.setName(first + u"/other"_s);
        other.componentComplete();
        QVERIFY(!core.next(u"sub"_s).isEmpty());
        name = other.name();
        snap(rows(5, 7));
        name = first;
        snap(rows(0, 3));
        announced->clear();
        seen.clear();
        connect(
            topic->rows(), &RowModel::countChanged, this,
            [this, &other] { topic->setName(other.name()); }, Qt::SingleShotConnection);
        patch({remove(0)});
        name = other.name();
        seq = 0;
        patch({});
        QCOMPARE(announced->count(), 1);
        QCOMPARE(seen.constFirst(), ids(rows(5, 7)));
    }

private:
    void deliver(QVariantMap message)
    {
        message.insert(u"topic"_s, name);
        core.send(message);
        core.send({{u"t"_s, u"val"_s}, {u"topic"_s, fence}, {u"data"_s, ++marks}});
        QTRY_COMPARE(marker->value().toInt(), marks);
    }

    void snap(const QVariantList &data, bool more = false)
    {
        deliver({{u"t"_s, u"snap"_s}, {u"seq"_s, seq}, {u"data"_s, data}, {u"more"_s, more}});
    }

    void part(const QVariantList &data, bool more)
    {
        deliver({{u"t"_s, u"rows"_s}, {u"seq"_s, seq}, {u"data"_s, data}, {u"more"_s, more}});
    }

    void patch(const QVariantList &ops)
    {
        deliver({{u"t"_s, u"list"_s}, {u"seq"_s, ++seq}, {u"ops"_s, ops}});
    }

    FakeCore core;
    const QString fence = u"fence"_s;
    std::unique_ptr<Topic> marker;
    std::unique_ptr<Topic> topic;
    std::unique_ptr<QSignalSpy> announced;
    QList<QStringList> seen;
    QVariantList latest;
    QString name;
    qint64 seq = 0;
    int marks = 0;
};

QTEST_GUILESS_MAIN(TopicListCheck)
#include "topiclistcheck.moc"
