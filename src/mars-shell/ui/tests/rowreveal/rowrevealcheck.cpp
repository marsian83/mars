#include <QQmlApplicationEngine>
#include <QQmlComponent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QtTest/QtTest>

#include <memory>

using namespace Qt::StringLiterals;

namespace {

constexpr int kUntilGivenUp = 2500;
constexpr int kFlashHeld = 100;
constexpr int kLaidOut = 100;

QQuickItem *namedIn(QQuickItem *outer, const QString &name)
{
    if (outer->objectName() == name)
        return outer;
    const QList<QQuickItem *> children = outer->childItems();
    for (QQuickItem *child : children) {
        if (QQuickItem *found = namedIn(child, name))
            return found;
    }
    return nullptr;
}

}

class RowRevealCheck : public QObject
{
    Q_OBJECT

public:
    static void initMain() { qputenv("QT_QPA_PLATFORM", "offscreen"); }

private Q_SLOTS:
    void init();
    void cleanup();
    void theKeysLandOnTheRowThatFlashes();
    void theKeysWaitForARowThatComesLate();
    void keysThatWentElsewhereStayThere();
    void theKeysAreOwedAcrossASecondSearch();
    void theFlashHoldsUntilThePageAndItsListAreStill();
    void aPageLeftTakesItsFlashAlong();
    void aListShownLateIsLookedThroughThen();
    void thePointersFocusStaysWhereItWas();
    void focusThatLeavesAndReturnsStopsNothing();
    void aKeyStopsIt();
    void anArrowWhileTheKeysWaitLandsThemFirst();
    void aHeldKeyStopsNothing();
    void whatStandsBesideTheListFlashesOnALaterVisit();
    void aClickStopsIt();
    void aTypedLetterStopsNothing();
    void aRowThatNeverComesLeavesTheKeysOnThePage();
    void aHeadingFlashesAndTheKeysLandUnderIt();
    void withoutARowTheKeysLandFirst();

private:
    void open(const QString &title, bool byKeys);
    void arrive();
    void focusOn(const QString &name) { namedIn(m_scene.get(), name)->forceActiveFocus(); }
    QString focused() const;
    const QString &flashed() const { return m_flashed; }
    int flashes() const { return m_flashes; }
    bool washes() const { return m_flash->property("level").toReal() > 0; }

    QQmlApplicationEngine m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_scene;
    QQuickItem *m_page = nullptr;
    QQuickItem *m_flash = nullptr;
    int m_flashes = 0;
    QString m_flashed;
};

void RowRevealCheck::init()
{
    m_window = std::make_unique<QQuickWindow>();
    m_window->resize(400, 400);
    QQmlComponent component(&m_engine, u"Mars"_s, u"Scene"_s);
    m_scene.reset(qobject_cast<QQuickItem *>(component.create()));
    QVERIFY2(m_scene, qPrintable(component.errorString()));
    m_scene->setParentItem(m_window->contentItem());
    m_page = m_scene->property("page").value<QQuickItem *>();
    m_flash = m_scene->property("flash").value<QQuickItem *>();
    QVERIFY(m_flash);
    connect(m_flash, &QQuickItem::visibleChanged, this, [this] {
        if (!washes())
            return;
        ++m_flashes;
        const QQuickItem *row = m_flash->parentItem();
        m_flashed = row->property("title").toString() + row->property("text").toString();
    });
    m_flashes = 0;
    m_flashed.clear();
    m_window->show();
    m_window->requestActivate();
    QVERIFY(QTest::qWaitForWindowActive(m_window.get()));
    focusOn(u"elsewhere"_s);
}

void RowRevealCheck::cleanup()
{
    if (m_flash)
        m_flash->disconnect(this);
    m_flash = nullptr;
    m_scene.reset();
    m_window.reset();
}

QString RowRevealCheck::focused() const
{
    const QQuickItem *focus = m_window->activeFocusItem();
    return focus ? focus->objectName() : QString();
}

void RowRevealCheck::open(const QString &title, bool byKeys)
{
    QMetaObject::invokeMethod(m_page, "reveal", title);
    if (byKeys)
        QMetaObject::invokeMethod(m_page, "landKeys");
    m_page->setVisible(true);
}

void RowRevealCheck::arrive()
{
    QTest::qWait(kLaidOut);
    m_scene->setProperty("arrived", true);
}

void RowRevealCheck::theKeysLandOnTheRowThatFlashes()
{
    open(u"Wanted"_s, true);
    QCOMPARE(flashes(), 1);
    QCOMPARE(flashed(), u"Wanted"_s);
    QCOMPARE(focused(), u"Wanted.keys"_s);
}

void RowRevealCheck::theKeysWaitForARowThatComesLate()
{
    m_scene->setProperty("arrived", false);
    open(u"Wanted"_s, true);
    QTest::qWait(200);
    QCOMPARE(flashes(), 0);
    QVERIFY(m_page->hasActiveFocus());
    QCOMPARE(focused(), QString());
    arrive();
    QTRY_COMPARE(flashes(), 1);
    QCOMPARE(flashed(), u"Wanted"_s);
    QCOMPARE(focused(), u"Wanted.keys"_s);
}

void RowRevealCheck::keysThatWentElsewhereStayThere()
{
    m_scene->setProperty("arrived", false);
    open(u"Wanted"_s, true);
    focusOn(u"elsewhere"_s);
    arrive();
    QTRY_COMPARE(flashed(), u"Wanted"_s);
    QCOMPARE(focused(), u"elsewhere"_s);
}

void RowRevealCheck::theKeysAreOwedAcrossASecondSearch()
{
    m_scene->setProperty("arrived", false);
    open(u"Wanted"_s, true);
    QMetaObject::invokeMethod(m_page, "reveal", u"Last"_s);
    arrive();
    QTRY_COMPARE(flashed(), u"Last"_s);
    QCOMPARE(focused(), u"Last.keys"_s);
}

void RowRevealCheck::theFlashHoldsUntilThePageAndItsListAreStill()
{
    QObject *list = m_page->property("scroller").value<QObject *>();
    m_page->setProperty("fadedIn", false);
    list->setProperty("gliding", true);
    open(u"Wanted"_s, false);
    QTest::qWait(3 * kFlashHeld);
    QVERIFY(washes());
    m_page->setProperty("fadedIn", true);
    QTest::qWait(3 * kFlashHeld);
    QVERIFY(washes());
    list->setProperty("gliding", false);
    QVERIFY(washes());
    QTRY_VERIFY(!washes());
    QCOMPARE(flashes(), 1);
}

void RowRevealCheck::aPageLeftTakesItsFlashAlong()
{
    m_page->setProperty("fadedIn", false);
    open(u"Wanted"_s, false);
    QTRY_VERIFY(washes());
    m_page->setVisible(false);
    QTRY_VERIFY(!washes());
}

void RowRevealCheck::aListShownLateIsLookedThroughThen()
{
    m_page->setProperty("listShown", false);
    open(u"Wanted"_s, false);
    QTest::qWait(200);
    QCOMPARE(flashes(), 0);
    m_page->setProperty("listShown", true);
    QCOMPARE(flashed(), u"Wanted"_s);
}

void RowRevealCheck::thePointersFocusStaysWhereItWas()
{
    open(u"Wanted"_s, false);
    QCOMPARE(flashed(), u"Wanted"_s);
    QCOMPARE(focused(), u"elsewhere"_s);
}

void RowRevealCheck::focusThatLeavesAndReturnsStopsNothing()
{
    m_scene->setProperty("arrived", false);
    open(u"Wanted"_s, false);
    focusOn(u"First.keys"_s);
    focusOn(u"elsewhere"_s);
    focusOn(u"First.keys"_s);
    arrive();
    QTRY_COMPARE(flashed(), u"Wanted"_s);
}

void RowRevealCheck::aKeyStopsIt()
{
    m_scene->setProperty("arrived", false);
    open(u"Wanted"_s, true);
    QTest::keyClick(m_window.get(), Qt::Key_Tab);
    QCOMPARE(focused(), u"First.keys"_s);
    arrive();
    QTest::qWait(200);
    QCOMPARE(flashes(), 0);
    QCOMPARE(focused(), u"First.keys"_s);
}

void RowRevealCheck::anArrowWhileTheKeysWaitLandsThemFirst()
{
    m_scene->setProperty("arrived", false);
    open(u"Wanted"_s, true);
    QTest::keyClick(m_window.get(), Qt::Key_Down);
    QTRY_COMPARE(focused(), u"First.keys"_s);
    arrive();
    QTest::qWait(200);
    QCOMPARE(flashes(), 0);
    QCOMPARE(focused(), u"First.keys"_s);
}

void RowRevealCheck::aHeldKeyStopsNothing()
{
    m_scene->setProperty("arrived", false);
    open(u"Wanted"_s, true);
    QKeyEvent held(QEvent::KeyPress, Qt::Key_Return, Qt::NoModifier, QString(), true);
    QCoreApplication::sendEvent(m_window.get(), &held);
    arrive();
    QTRY_COMPARE(flashed(), u"Wanted"_s);
    QCOMPARE(focused(), u"Wanted.keys"_s);
}

void RowRevealCheck::whatStandsBesideTheListFlashesOnALaterVisit()
{
    m_page->setVisible(true);
    m_page->setVisible(false);
    open(u"Beside"_s, false);
    QTRY_COMPARE(flashed(), u"Beside"_s);
}

void RowRevealCheck::aClickStopsIt()
{
    m_scene->setProperty("arrived", false);
    open(u"Wanted"_s, false);
    QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, QPoint(200, 390));
    arrive();
    QTest::qWait(200);
    QCOMPARE(flashes(), 0);
}

void RowRevealCheck::aTypedLetterStopsNothing()
{
    m_scene->setProperty("arrived", false);
    open(u"Wanted"_s, false);
    QTest::keyClick(m_window.get(), Qt::Key_A);
    arrive();
    QTRY_COMPARE(flashed(), u"Wanted"_s);
}

void RowRevealCheck::aRowThatNeverComesLeavesTheKeysOnThePage()
{
    open(u"Nowhere"_s, true);
    QTRY_COMPARE_WITH_TIMEOUT(focused(), u"First.keys"_s, kUntilGivenUp);
    QCOMPARE(flashes(), 0);
}

void RowRevealCheck::aHeadingFlashesAndTheKeysLandUnderIt()
{
    open(u"Heading"_s, true);
    QCOMPARE(flashed(), u"Heading"_s);
    QCOMPARE(focused(), u"Under heading.keys"_s);
}

void RowRevealCheck::withoutARowTheKeysLandFirst()
{
    QMetaObject::invokeMethod(m_page, "landKeys");
    m_page->setVisible(true);
    QCOMPARE(focused(), u"First.keys"_s);
}

QTEST_MAIN(RowRevealCheck)

#include "rowrevealcheck.moc"
