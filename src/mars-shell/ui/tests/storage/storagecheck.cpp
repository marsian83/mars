#include <QQmlComponent>
#include <QQmlEngine>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

QVariantMap row(const QString &id, const QString &kind, double bytes)
{
    return {{u"id"_s, id},
            {u"kind"_s, kind},
            {u"bytes"_s, bytes},
            {u"safe_bytes"_s, bytes},
            {u"known"_s, u"now"_s},
            {u"items"_s, 4},
            {u"names"_s, QVariantList()},
            {u"used_by"_s, QVariantList()}};
}

QVariantMap disk(bool counting, const QVariant &grew)
{
    return {{u"total"_s, 100.0}, {u"free"_s, 40.0}, {u"counting"_s, counting}, {u"grew"_s, grew}};
}

const QVariant nothingGrew = QVariant::fromValue(nullptr);

}

class StorageCheck : public QObject
{
    Q_OBJECT
private Q_SLOTS:
    void init()
    {
        QQmlComponent component(&engine, u"Mars"_s, u"StorageFacts"_s);
        facts.reset(component.create());
        QVERIFY2(facts, qPrintable(component.errorString()));
        facts->setProperty("rows", QVariantList{trash, shaders, games, videos});
    }

    void aSortWaitsForTheHandToLeave()
    {
        facts->setProperty("isHeld", true);
        facts->setProperty("rows", QVariantList{shaders, trash, videos, games});
        QCOMPARE(listed("safe"), QStringList({u"trash"_s, u"shaders"_s}));
        QCOMPARE(listed("big"), QStringList({u"games"_s, u"videos"_s}));
        facts->setProperty("isHeld", false);
        QCOMPARE(listed("safe"), QStringList({u"shaders"_s, u"trash"_s}));
        QCOMPARE(listed("big"), QStringList({u"videos"_s, u"games"_s}));
    }

    void aRowThatIsGoneStandsStillAndEmptyUntilTheHandLeaves()
    {
        facts->setProperty("isHeld", true);
        facts->setProperty("rows", QVariantList{shaders, videos, installers});
        QCOMPARE(listed("safe"), QStringList({u"trash"_s, u"shaders"_s}));
        QCOMPARE(listed("look"), QStringList());
        QVariant gone;
        QVERIFY(QMetaObject::invokeMethod(facts.get(), "row", qReturnArg(gone), u"trash"_s));
        QCOMPARE(gone.toMap().value(u"safe_bytes"_s).toDouble(), 0.0);
        QCOMPARE(gone.toMap().value(u"items"_s).toInt(), 0);
        facts->setProperty("isHeld", false);
        QCOMPARE(listed("safe"), QStringList({u"shaders"_s}));
        QCOMPARE(listed("look"), QStringList({u"installers"_s}));
    }

    void whatGrewComesAndGoesWithTheSort()
    {
        const QVariantMap grown{{u"bytes"_s, 9.0}};
        facts->setProperty("disk", disk(true, grown));
        QCOMPARE(grew(), 9.0);
        facts->setProperty("isHeld", true);
        facts->setProperty("disk", disk(false, nothingGrew));
        QCOMPARE(grew(), 9.0);
        facts->setProperty("isHeld", false);
        QCOMPARE(grew(), 0.0);
    }

private:
    QStringList listed(const char *group) const { return facts->property(group).toStringList(); }
    double grew() const { return facts->property("grew").toMap().value(u"bytes"_s).toDouble(); }

    const QVariantMap trash = row(u"trash"_s, u"safe"_s, 9);
    const QVariantMap shaders = row(u"shaders"_s, u"safe"_s, 5);
    const QVariantMap games = row(u"games"_s, u"big"_s, 50);
    const QVariantMap videos = row(u"videos"_s, u"big"_s, 20);
    const QVariantMap installers = row(u"installers"_s, u"look"_s, 3);
    QQmlEngine engine;
    std::unique_ptr<QObject> facts;
};

QTEST_GUILESS_MAIN(StorageCheck)

#include "storagecheck.moc"
