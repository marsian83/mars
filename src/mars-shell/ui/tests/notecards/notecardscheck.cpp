#include <QQmlApplicationEngine>
#include <QQmlComponent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QtTest/QtTest>

#include <algorithm>
#include <memory>

using namespace Qt::StringLiterals;

namespace {

constexpr int kKeptMost = 50;
constexpr int kBurst = 20;
const QString kCardName = u"notifications.card."_s;

QVariantMap note(int id, const QString &group, const QString &summary = u"Boats at noon"_s)
{
    return {{u"id"_s, QString::number(id)},
            {u"group"_s, group},
            {u"app"_s, group.toUpper()},
            {u"summary"_s, summary},
            {u"actions"_s, QVariantList{QVariantList{u"open"_s, u"Open"_s}}},
            {u"code"_s, QVariant::fromValue(nullptr)}};
}

QString appOf(int id)
{
    return u"app%1"_s.arg(id % 5);
}

void cardsIn(QQuickItem *outer, QList<QQuickItem *> &found)
{
    if (outer->objectName().startsWith(kCardName))
        found.append(outer);
    const QList<QQuickItem *> children = outer->childItems();
    for (QQuickItem *child : children)
        cardsIn(child, found);
}

}

class NoteCardsCheck : public QObject
{
    Q_OBJECT

public:
    static void initMain() { qputenv("QT_QPA_PLATFORM", "offscreen"); }

private Q_SLOTS:
    void init();
    void cleanup();
    void oneNewNoteMakesOneCard();
    void aGroupThatGetsANoteMovesUpWithItsCards();
    void aReplacedNoteKeepsItsCard();
    void aNoteThatChangesAppIsTheOnlyOneMadeAgain();
    void anOlderNoteReplacedMovesToTheTopOfItsGroupWithItsCard();
    void aCardComesBackWhenItsDismissFails();
    void aDismissThatFailsAfterItsCardIsGoneIsLeftAlone();
    void theOldestDroppingOutMakesOnlyTheNewCard();
    void atTheEndOfTheListTheCardsInViewStayWhenOneArrives();
    void aBurstMakesOneCardEach();
    void clearingDuringABurstMakesOnlyWhatArrived();
    void clearingAllAndStartingAgain();
    void anOpenReplyFieldFollowsItsDraft();

private:
    void arrives(const QVariantMap &row);
    void history(const QVariantList &rows);
    int made() const { return m_scene->property("made").toInt(); }
    QList<QQuickItem *> cards() const;
    bool showsTheHistory() const;

    QQmlApplicationEngine m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_scene;
    QVariantList m_rows;
    int m_nextId = 0;
};

void NoteCardsCheck::init()
{
    QQmlComponent scene(&m_engine, u"Mars"_s, u"Scene"_s);
    m_window = std::make_unique<QQuickWindow>();
    m_scene.reset(qobject_cast<QQuickItem *>(scene.create()));
    QVERIFY2(m_scene, qPrintable(scene.errorString()));
    m_scene->setParentItem(m_window->contentItem());
    m_window->resize(400, 2000);
    m_window->show();
    QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    QVariantList rows;
    for (m_nextId = 0; m_nextId < kKeptMost; ++m_nextId)
        rows.prepend(note(m_nextId, appOf(m_nextId)));
    history(rows);
    QTRY_VERIFY(showsTheHistory());
}

void NoteCardsCheck::cleanup()
{
    m_scene.reset();
    m_window.reset();
}

void NoteCardsCheck::history(const QVariantList &rows)
{
    m_rows = rows;
    QVERIFY(QMetaObject::invokeMethod(m_scene.get(), "show", Q_ARG(QVariant, QVariant(m_rows))));
}

void NoteCardsCheck::arrives(const QVariantMap &row)
{
    QVariantList rows = m_rows;
    rows.prepend(row);
    while (rows.size() > kKeptMost)
        rows.removeLast();
    history(rows);
}

QList<QQuickItem *> NoteCardsCheck::cards() const
{
    QList<QQuickItem *> found;
    cardsIn(m_scene.get(), found);
    std::sort(found.begin(), found.end(), [](QQuickItem *a, QQuickItem *b) {
        return a->mapToScene({}).y() < b->mapToScene({}).y();
    });
    return found;
}

bool NoteCardsCheck::showsTheHistory() const
{
    QStringList groups;
    for (const QVariant &row : m_rows) {
        const QString group = row.toMap().value(u"group"_s).toString();
        if (!groups.contains(group))
            groups.append(group);
    }
    QStringList wanted;
    for (const QString &group : std::as_const(groups)) {
        for (const QVariant &row : m_rows) {
            const QVariantMap map = row.toMap();
            if (map.value(u"group"_s).toString() == group)
                wanted.append(map.value(u"id"_s).toString() + u' ' +
                              map.value(u"summary"_s).toString());
        }
    }
    QStringList shown;
    const QList<QQuickItem *> found = cards();
    for (const QQuickItem *card : found) {
        const QVariantMap map = card->property("note").toMap();
        shown.append(card->objectName().mid(kCardName.size()) + u' ' +
                     map.value(u"summary"_s).toString());
    }
    return shown == wanted;
}

void NoteCardsCheck::oneNewNoteMakesOneCard()
{
    const int before = made();
    arrives(note(m_nextId++, u"new"_s));
    QCOMPARE(made() - before, 1);
    QTRY_VERIFY(showsTheHistory());
}

void NoteCardsCheck::aGroupThatGetsANoteMovesUpWithItsCards()
{
    const int before = made();
    const QList<QQuickItem *> last = cards();
    const QPointer<QQuickItem> kept = last.at(last.size() - 2);
    arrives(note(m_nextId++, appOf(0)));
    QCOMPARE(made() - before, 1);
    QTRY_VERIFY(showsTheHistory());
    QVERIFY(kept);
}

void NoteCardsCheck::aReplacedNoteKeepsItsCard()
{
    const int before = made();
    const QPointer<QQuickItem> first = cards().first();
    QVariantList rows = m_rows;
    rows[0] = note(kKeptMost - 1, appOf(kKeptMost - 1), u"Boats at one"_s);
    history(rows);
    QCOMPARE(made() - before, 0);
    QTRY_VERIFY(showsTheHistory());
    QVERIFY(first);
    QCOMPARE(first->property("note").toMap().value(u"summary"_s).toString(), u"Boats at one"_s);
}

void NoteCardsCheck::anOlderNoteReplacedMovesToTheTopOfItsGroupWithItsCard()
{
    const int before = made();
    const QPointer<QQuickItem> older = cards().at(1);
    QVERIFY(older);
    const int id = older->objectName().mid(kCardName.size()).toInt();
    QVERIFY(older != cards().first());
    QVariantList rows = m_rows;
    rows.removeIf([&](const QVariant &row) {
        return row.toMap().value(u"id"_s).toString() == QString::number(id);
    });
    rows.prepend(note(id, appOf(id), u"Boats at one"_s));
    history(rows);
    QCOMPARE(made() - before, 0);
    QTRY_VERIFY(showsTheHistory());
    QVERIFY(older);
    QCOMPARE(cards().first(), older.data());
}

void NoteCardsCheck::aCardComesBackWhenItsDismissFails()
{
    QObject *core = m_engine.singletonInstance<QObject *>("Mars", "Core");
    QVERIFY(core);
    QQuickItem *card = cards().first();
    QVERIFY(QMetaObject::invokeMethod(card, "dismiss"));
    QCOMPARE(card->property("broughtBack").toInt(), 0);
    core->setProperty("failing", true);
    QVERIFY(QMetaObject::invokeMethod(card, "dismiss"));
    core->setProperty("failing", false);
    QCOMPARE(card->property("broughtBack").toInt(), 1);
}

void NoteCardsCheck::aDismissThatFailsAfterItsCardIsGoneIsLeftAlone()
{
    QObject *core = m_engine.singletonInstance<QObject *>("Mars", "Core");
    QVERIFY(core);
    const QPointer<QQuickItem> card = cards().first();
    const QString id = card->objectName().mid(kCardName.size());
    core->setProperty("holding", true);
    QVERIFY(QMetaObject::invokeMethod(card, "dismiss"));
    core->setProperty("holding", false);
    QVariantList rows = m_rows;
    rows.removeIf([&](const QVariant &row) { return row.toMap().value(u"id"_s).toString() == id; });
    history(rows);
    QTRY_VERIFY(!card);
    QTest::failOnWarning();
    QVERIFY(QMetaObject::invokeMethod(core, "answerHeld"));
}

void NoteCardsCheck::aNoteThatChangesAppIsTheOnlyOneMadeAgain()
{
    const int before = made();
    QVariantList rows = m_rows;
    rows[7] = note(kKeptMost - 8, u"new"_s);
    history(rows);
    QCOMPARE(made() - before, 1);
    QTRY_VERIFY(showsTheHistory());
}

void NoteCardsCheck::theOldestDroppingOutMakesOnlyTheNewCard()
{
    const int before = made();
    arrives(note(m_nextId++, appOf(3)));
    QCOMPARE(made() - before, 1);
    QTRY_COMPARE(cards().size(), kKeptMost);
    QTRY_VERIFY(showsTheHistory());
}

void NoteCardsCheck::atTheEndOfTheListTheCardsInViewStayWhenOneArrives()
{
    QVariantList kept;
    for (int id = kKeptMost; id > 1; --id)
        kept.append(note(id, appOf(id)));
    kept.append(note(1, appOf(kKeptMost)));
    history(kept);
    QTRY_VERIFY(showsTheHistory());
    auto *scroller = m_scene->findChild<QQuickItem *>(u"scroller"_s);
    QTRY_VERIFY(scroller->property("contentHeight").toReal() > scroller->height());
    QQuickItem *last = cards().last();
    for (int id = kKeptMost + 1; id < kKeptMost + 4; ++id) {
        const double end = scroller->property("contentHeight").toReal() - scroller->height();
        scroller->setProperty("contentY", end);
        const QPointF seen = last->mapToScene({});
        kept.prepend(note(id, appOf(kKeptMost - 1)));
        kept.removeLast();
        history(kept);
        QTRY_VERIFY(showsTheHistory());
        QTRY_COMPARE(scroller->property("contentHeight").toReal() - scroller->height(), end);
        QCOMPARE(last->mapToScene({}), seen);
        kept.removeLast();
        kept.append(note(1000 + id, appOf(kKeptMost)));
        history(kept);
        QTRY_VERIFY(showsTheHistory());
    }
}

void NoteCardsCheck::aBurstMakesOneCardEach()
{
    const int before = made();
    for (int i = 0; i < kBurst; ++i)
        arrives(note(m_nextId++, appOf(i * 3)));
    QCOMPARE(made() - before, kBurst);
    QTRY_VERIFY(showsTheHistory());
}

void NoteCardsCheck::clearingDuringABurstMakesOnlyWhatArrived()
{
    const int before = made();
    for (int i = 0; i < kBurst; ++i) {
        arrives(note(m_nextId++, appOf(i)));
        if (i == kBurst / 2) {
            QVariantList rows = m_rows;
            rows.removeIf(
                [](const QVariant &row) { return row.toMap().value(u"group"_s) == appOf(2); });
            history(rows);
        }
    }
    QCOMPARE(made() - before, kBurst);
    QTRY_VERIFY(showsTheHistory());
}

void NoteCardsCheck::clearingAllAndStartingAgain()
{
    history({});
    QTRY_COMPARE(cards().size(), 0);
    const int before = made();
    arrives(note(m_nextId++, appOf(1)));
    QCOMPARE(made() - before, 1);
    QTRY_VERIFY(showsTheHistory());
}

void NoteCardsCheck::anOpenReplyFieldFollowsItsDraft()
{
    QQmlComponent component(&m_engine, u"Mars"_s, u"DraftScene"_s);
    const std::unique_ptr<QQuickItem> scene(qobject_cast<QQuickItem *>(component.create()));
    QVERIFY2(scene, qPrintable(component.errorString()));
    const auto keep = [&](const QString &text) {
        QMetaObject::invokeMethod(scene.get(), "keep", Q_ARG(QString, text));
    };
    const auto typed = [&] {
        const std::function<QString(QQuickItem *)> search = [&](QQuickItem *item) -> QString {
            if (item->inherits("QQuickTextInput"))
                return item->property("text").toString();
            const QList<QQuickItem *> children = item->childItems();
            for (QQuickItem *child : children) {
                const QString found = search(child);
                if (!found.isNull())
                    return found;
            }
            return {};
        };
        return search(scene.get());
    };
    keep(u"h"_s);
    QTRY_COMPARE(typed(), u"h"_s);
    keep(u"hello"_s);
    QCOMPARE(typed(), u"hello"_s);
    keep(u""_s);
    QCOMPARE(typed(), u""_s);
    QMetaObject::invokeMethod(scene.get(), "drop");
    QCOMPARE(scene->property("field").toString(), u"closed"_s);
    bool kept = true;
    QMetaObject::invokeMethod(scene.get(), "kept", Q_RETURN_ARG(bool, kept));
    QVERIFY(!kept);
}

QTEST_MAIN(NoteCardsCheck)

#include "notecardscheck.moc"
