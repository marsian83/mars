#include <QQmlApplicationEngine>
#include <QQmlComponent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QWheelEvent>
#include <QtTest/QtTest>

#include <memory>

using namespace Qt::StringLiterals;

namespace {

constexpr int kRow = 40;
constexpr int kStart = 100;
constexpr int kPastThreshold = 200;
constexpr int kSettleMs = 1500;

QVariantMap note(const QString &summary, int ts = 1)
{
    return {{u"id"_s, u"1"_s},       {u"app"_s, u"Alice"_s}, {u"ts"_s, ts},
            {u"summary"_s, summary}, {u"body"_s, u"hi"_s},   {u"actions"_s, QVariantList{}}};
}

}

class NoteSwipeCheck : public QObject
{
    Q_OBJECT

public:
    static void initMain() { qputenv("QT_QPA_PLATFORM", "offscreen"); }

private Q_SLOTS:
    void init();
    void cleanup();
    void aSwipeDismisses();
    void aNoteReplacedWhileItsCardLeavesStays();
    void aNoteReplacedUnderTheFingerStays();
    void aNoteReplacedDuringATouchpadSwipeStays();
    void aNoteSentAgainUnchangedUnderTheFingerIsDismissed();
    void aCardBroughtBackShows();
    void aTouchpadSwipeThatStaysPutDismisses();
    void aTouchpadSwipeThatLosesItsCardIsGivenUp();
    void aTouchpadSwipeAfterAGivenUpOneDismisses();

private:
    void show(const QString &summary) { m_scene->setProperty("note", note(summary)); }
    int dismissed() const { return m_scene->property("dismissed").toInt(); }
    QQuickItem *card() const { return m_scene->findChild<QQuickItem *>(u"card"_s); }
    bool resting() const;
    void press() { QTest::mousePress(m_window.get(), Qt::LeftButton, {}, {kStart, kRow}); }
    void dragTo(int from, int to);
    void release(int x) { QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, {x, kRow}, 100); }
    void scroll(int dx, Qt::ScrollPhase phase);

    QQmlApplicationEngine m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_scene;
};

void NoteSwipeCheck::init()
{
    QQmlComponent scene(&m_engine, u"Mars"_s, u"Scene"_s);
    m_window = std::make_unique<QQuickWindow>();
    m_scene.reset(qobject_cast<QQuickItem *>(scene.create()));
    QVERIFY2(m_scene, qPrintable(scene.errorString()));
    m_scene->setParentItem(m_window->contentItem());
    m_window->resize(400, 600);
    m_window->show();
    QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    show(u"hi"_s);
    QTRY_VERIFY(card()->height() > kRow);
}

void NoteSwipeCheck::cleanup()
{
    m_scene.reset();
    m_window.reset();
}

bool NoteSwipeCheck::resting() const
{
    const QQuickItem *holder = card()->childItems().first();
    for (const QQuickItem *child : card()->childItems()) {
        if (child->width() == card()->width() && !child->childItems().isEmpty())
            holder = child;
    }
    return card()->height() > kRow && qAbs(holder->x()) < 1 && holder->opacity() > 0.99;
}

void NoteSwipeCheck::dragTo(int from, int to)
{
    const int step = to > from ? 20 : -20;
    for (int x = from + step; step > 0 ? x <= to : x >= to; x += step)
        QTest::mouseMove(m_window.get(), {x, kRow}, 10);
}

void NoteSwipeCheck::scroll(int dx, Qt::ScrollPhase phase)
{
    const QPointF at(kStart, kRow);
    QWheelEvent event(at, m_window->mapToGlobal(at), {dx, 0}, {dx * 8, 0}, Qt::NoButton,
                      Qt::NoModifier, phase, false);
    QCoreApplication::sendEvent(m_window.get(), &event);
}

void NoteSwipeCheck::aSwipeDismisses()
{
    press();
    dragTo(kStart, kStart + kPastThreshold);
    release(kStart + kPastThreshold);
    QTRY_COMPARE(dismissed(), 1);
}

void NoteSwipeCheck::aNoteReplacedWhileItsCardLeavesStays()
{
    press();
    dragTo(kStart, kStart + kPastThreshold);
    release(kStart + kPastThreshold);
    QCOMPARE(dismissed(), 0);
    show(u"urgent"_s);
    QTest::qWait(kSettleMs);
    QCOMPARE(dismissed(), 0);
    QVERIFY(resting());
}

void NoteSwipeCheck::aNoteReplacedUnderTheFingerStays()
{
    press();
    dragTo(kStart, kStart + kPastThreshold);
    show(u"urgent"_s);
    dragTo(kStart + kPastThreshold, kStart + kPastThreshold + 40);
    release(kStart + kPastThreshold + 40);
    QTest::qWait(kSettleMs);
    QCOMPARE(dismissed(), 0);
    QVERIFY(resting());
    press();
    dragTo(kStart, kStart + kPastThreshold);
    release(kStart + kPastThreshold);
    QTRY_COMPARE(dismissed(), 1);
}

void NoteSwipeCheck::aNoteReplacedDuringATouchpadSwipeStays()
{
    scroll(0, Qt::ScrollBegin);
    for (int i = 0; i < 10; ++i)
        scroll(20, Qt::ScrollUpdate);
    show(u"urgent"_s);
    for (int i = 0; i < 10; ++i)
        scroll(20, Qt::ScrollUpdate);
    scroll(0, Qt::ScrollEnd);
    QTest::qWait(kSettleMs);
    QCOMPARE(dismissed(), 0);
    QVERIFY(resting());
}

void NoteSwipeCheck::aNoteSentAgainUnchangedUnderTheFingerIsDismissed()
{
    press();
    dragTo(kStart, kStart + kPastThreshold);
    m_scene->setProperty("note", note(u"hi"_s, 2));
    release(kStart + kPastThreshold);
    QTRY_COMPARE(dismissed(), 1);
}

void NoteSwipeCheck::aCardBroughtBackShows()
{
    press();
    dragTo(kStart, kStart + kPastThreshold);
    release(kStart + kPastThreshold);
    QTRY_COMPARE(dismissed(), 1);
    QCOMPARE(card()->height(), 0);
    QVERIFY(QMetaObject::invokeMethod(card(), "back"));
    QTRY_VERIFY(resting());
}

void NoteSwipeCheck::aTouchpadSwipeThatStaysPutDismisses()
{
    scroll(0, Qt::ScrollBegin);
    for (int i = 0; i < 10; ++i)
        scroll(20, Qt::ScrollUpdate);
    QTRY_COMPARE(dismissed(), 1);
}

void NoteSwipeCheck::aTouchpadSwipeThatLosesItsCardIsGivenUp()
{
    scroll(0, Qt::ScrollBegin);
    for (int i = 0; i < 10; ++i)
        scroll(20, Qt::ScrollUpdate);
    m_scene->findChild<QQuickItem *>(u"above"_s)->setHeight(200);
    QTest::qWait(kSettleMs);
    QCOMPARE(dismissed(), 0);
    QTRY_VERIFY(resting());
}

void NoteSwipeCheck::aTouchpadSwipeAfterAGivenUpOneDismisses()
{
    scroll(0, Qt::ScrollBegin);
    for (int i = 0; i < 10; ++i)
        scroll(20, Qt::ScrollUpdate);
    QQuickItem *above = m_scene->findChild<QQuickItem *>(u"above"_s);
    above->setHeight(200);
    QTest::qWait(kSettleMs);
    QCOMPARE(dismissed(), 0);
    above->setHeight(0);
    QTRY_COMPARE(card()->y(), 0);
    QTRY_VERIFY(resting());
    scroll(0, Qt::ScrollBegin);
    for (int i = 0; i < 10; ++i)
        scroll(20, Qt::ScrollUpdate);
    QTRY_COMPARE(dismissed(), 1);
}

QTEST_MAIN(NoteSwipeCheck)

#include "noteswipecheck.moc"
