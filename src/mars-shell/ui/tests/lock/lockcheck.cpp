#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QtTest>

#include "motion.h"
#include "spring.h"

using namespace Qt::StringLiterals;

void qml_register_types_Mars();

class SessionLock : public QObject
{
    Q_OBJECT
    Q_PROPERTY(Stage stage READ stage NOTIFY stageChanged)
    Q_PROPERTY(bool held READ held NOTIFY stageChanged)
    Q_PROPERTY(bool allowed READ allowed CONSTANT)
public:
    enum class Stage { Unlocked, Locking, Locked };
    Q_ENUM(Stage)

    using QObject::QObject;

    Stage stage() const { return m_stage; }
    bool held() const { return m_stage != Stage::Unlocked; }
    static bool allowed() { return true; }

    Q_INVOKABLE void lock() { become(Stage::Locking); }
    Q_INVOKABLE void unlock() { become(Stage::Unlocked); }
    void become(Stage stage)
    {
        m_stage = stage;
        Q_EMIT stageChanged();
    }

Q_SIGNALS:
    void stageChanged();
    void refused();

private:
    Stage m_stage = Stage::Unlocked;
};

namespace {

constexpr double kTravelMm = 36;
constexpr auto kDrawnElsewhere = {"FingerprintMark", "GlassClock",  "Lift",       "LockBackdrop",
                                  "LockField",       "LockLine",    "LockNowBar", "LockOpening",
                                  "LockPeople",      "LockPrivacy", "Shake",      "Txt"};

QVariantMap fourFingers(const QString &phase, double share, double speed = 0)
{
    return {{u"phase"_s, phase},
            {u"fingers"_s, 4},
            {u"super"_s, true},
            {u"travel"_s, -share * kTravelMm},
            {u"speed"_s, speed}};
}

}

class LockCheck : public QObject
{
    Q_OBJECT

    SessionLock *m_session = nullptr;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QObject> m_lock;

    QQuickItem *veil() const
    {
        return qobject_cast<QQuickItem *>(QQmlListReference(m_lock.get(), "veilFaces").at(0));
    }
    QQuickItem *lockedFace() const
    {
        const auto *surface = QQmlListReference(m_lock.get(), "surfaces").at(0);
        return qobject_cast<const QQuickWindow *>(surface)
            ->contentItem()
            ->childItems()
            .constFirst();
    }
    static qsizetype flashesUnder(const QQuickItem *item)
    {
        qsizetype found = item->property("colour").toString() == u"yellow"_s ? 1 : 0;
        for (const QQuickItem *child : item->childItems())
            found += flashesUnder(child);
        return found;
    }
    bool veiled() const { return m_lock->property("veiled").toBool(); }
    void swipe(const QVariantMap &fingers)
    {
        QMetaObject::invokeMethod(m_lock.get(), "fingersMoved", Q_ARG(QVariant, fingers));
    }
    void cover() { QMetaObject::invokeMethod(m_lock.get(), "cover"); }

private Q_SLOTS:
    void initTestCase()
    {
        Feels::load();
        qml_register_types_Mars();
        for (const char *name : kDrawnElsewhere)
            qmlRegisterType(QUrl(u"qrc:/qt/qml/Mars/Blank.qml"_s), "Mars", 1, 0, name);
    }

    void init()
    {
        m_engine = std::make_unique<QQmlEngine>();
        m_session = new SessionLock(m_engine.get());
        qmlRegisterSingletonInstance("Mars", 1, 0, "SessionLock", m_session);
        QQmlComponent component(m_engine.get(), "Mars", "LockScreen");
        m_lock.reset(component.create());
        QVERIFY2(m_lock, qPrintable(component.errorString()));
        QVERIFY(veil());
    }

    void cleanup()
    {
        Motion::instance()->setReduced(false);
        m_lock.reset();
        m_engine.reset();
    }

    void itLocksOnlyBehindAWholeVeil_data()
    {
        QTest::addColumn<bool>("reduced");
        QTest::newRow("off") << false;
        QTest::newRow("on") << true;
    }

    void itLocksOnlyBehindAWholeVeil()
    {
        QFETCH(bool, reduced);
        Motion::instance()->setReduced(reduced);
        double opacityAsked = -1;
        double coverAsked = -1;
        connect(m_session, &SessionLock::stageChanged, this, [&] {
            if (m_session->stage() != SessionLock::Stage::Locking)
                return;
            opacityAsked = veil()->opacity();
            coverAsked = veil()->property("coverValue").toDouble();
        });
        cover();
        QTRY_VERIFY(m_session->held());
        QCOMPARE(opacityAsked, 1.0);
        QCOMPARE(coverAsked, 1.0);
    }

    void aTurnedSwitchStillLocksBehindAWholeVeil()
    {
        double opacityAsked = -1;
        connect(m_session, &SessionLock::stageChanged, this,
                [&] { opacityAsked = veil()->opacity(); });
        swipe(fourFingers(u"move"_s, 0.5));
        Motion::instance()->setReduced(true);
        QCOMPARE(veil()->opacity(), 0.5);
        swipe(fourFingers(u"end"_s, 0.6));
        QTRY_VERIFY(m_session->held());
        QCOMPARE(opacityAsked, 1.0);
    }

    void onceLockedNothingShowsThrough()
    {
        Motion::instance()->setReduced(true);
        m_session->lock();
        m_session->become(SessionLock::Stage::Locked);
        for (const double progress : {0.0, 0.4, 1.0, 1.06}) {
            QMetaObject::invokeMethod(lockedFace(), "follow", Q_ARG(double, progress));
            QCOMPARE(lockedFace()->opacity(), 1.0);
            Motion::instance()->setReduced(false);
            QCOMPARE(lockedFace()->opacity(), 1.0);
            Motion::instance()->setReduced(true);
            QCOMPARE(lockedFace()->opacity(), 1.0);
        }
    }

    void aSwipeGivenUpLeavesNothingBehind_data() { itLocksOnlyBehindAWholeVeil_data(); }

    void aSwipeGivenUpLeavesNothingBehind()
    {
        QFETCH(bool, reduced);
        Motion::instance()->setReduced(reduced);
        swipe(fourFingers(u"move"_s, 0.1));
        swipe(fourFingers(u"move"_s, 0.4));
        QVERIFY(veiled());
        swipe(fourFingers(u"end"_s, 0.4));
        QTRY_VERIFY(!veiled());
        QVERIFY(!m_session->held());
        QCOMPARE(veil()->property("coverValue").toDouble(), 0.0);
    }

    void unlockingStartsWholeAndEndsGone()
    {
        Motion::instance()->setReduced(true);
        m_session->lock();
        m_session->become(SessionLock::Stage::Locked);
        double opacityLeaving = -1;
        connect(m_session, &SessionLock::stageChanged, this,
                [&] { opacityLeaving = veil()->opacity(); });
        QMetaObject::invokeMethod(m_lock.get(), "leave");
        QTRY_VERIFY(!m_session->held());
        QCOMPARE(opacityLeaving, 1.0);
        QTRY_VERIFY(!veiled());
        QCOMPARE(veil()->opacity(), 0.0);
    }

    void aFlashShowsOnTheLockScreenAndLeaves()
    {
        m_session->lock();
        m_session->become(SessionLock::Stage::Locked);
        auto *flashes = m_lock->property("flashes").value<QObject *>();
        QCOMPARE(flashes->property("name").toString(), u"accessibility.flash"_s);
        QMetaObject::invokeMethod(flashes, "event", Q_ARG(QString, u"accessibility.flash"_s),
                                  Q_ARG(QVariant, QVariantMap({{u"colour"_s, u"yellow"_s}})));
        const auto washes = [&] { return flashesUnder(lockedFace()->parentItem()); };
        const auto *wash = flashes->property("wash").value<QObject *>();
        QCOMPARE(washes(), 1);
        QTRY_VERIFY(wash->property("value").toDouble() > 0.2);
        QTRY_VERIFY(!wash->property("showing").toBool());
        QTRY_COMPARE(washes(), 0);
    }
};

int main(int argc, char **argv)
{
    qputenv("QT_QPA_PLATFORM", "offscreen");
    qputenv("QT_QUICK_BACKEND", "software");
    QGuiApplication app(argc, argv);
    LockCheck check;
    return QTest::qExec(&check, argc, argv);
}

#include "lockcheck.moc"
