#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <algorithm>
#include <memory>

#include "design/barfaces.h"
#include "design/coast.h"
#include "motion/motion.h"
#include "motion/spring.h"

namespace {

constexpr double kFrame = 1.0 / 120;
constexpr double kFarAway = 100;
constexpr double kFlick = 5000;

struct Run
{
    double furthest = 0;
    int frames = 0;
};

}

class MotionCheck : public QObject
{
    Q_OBJECT

    std::unique_ptr<QQuickWindow> m_window;

    std::unique_ptr<Spring> springOn(QPointF feel)
    {
        auto spring = std::make_unique<Spring>(m_window->contentItem());
        spring->setFeel(feel);
        spring->componentComplete();
        return spring;
    }

    static Run runToTheEnd(Spring &spring)
    {
        constexpr int kTooMany = 2000;
        Run run;
        while (spring.running() && run.frames < kTooMany) {
            spring.advance(kFrame);
            run.furthest = std::max(run.furthest, spring.value());
            ++run.frames;
        }
        return run;
    }

private Q_SLOTS:
    void init()
    {
        m_window = std::make_unique<QQuickWindow>();
        m_window->show();
        QVERIFY(m_window->isVisible());
    }

    void cleanup()
    {
        Motion::instance()->setReduced(false);
        m_window.reset();
    }

    void offIsWhereItStarts() { QVERIFY(!Motion::reduced()); }

    void theUiHearsItFlip()
    {
        QQmlEngine engine;
        const auto *tokens = engine.singletonInstance<QObject *>("Mars", "Tokens");
        QVERIFY(tokens);
        QVERIFY(!tokens->property("reducedMotion").toBool());
        Motion::instance()->setReduced(true);
        QVERIFY(tokens->property("reducedMotion").toBool());
    }

    void offOvershootsAndTakesItsTime()
    {
        const auto spring = springOn(Feels::enter());
        spring->setTarget(kFarAway);
        const Run run = runToTheEnd(*spring);
        QVERIFY(run.furthest > kFarAway);
        QVERIFY(run.frames > 10);
    }

    void movementTakesOneFrame()
    {
        Motion::instance()->setReduced(true);
        const auto spring = springOn(Feels::enter());
        QSignalSpy running(spring.get(), &Spring::runningChanged);
        QSignalSpy settled(spring.get(), &Spring::settled);
        bool ranWhileMoving = false;
        connect(spring.get(), &Spring::valueChanged, this,
                [&] { ranWhileMoving |= spring->running(); });
        spring->setTarget(kFarAway);
        QCOMPARE(spring->value(), 0);
        QVERIFY(spring->running());
        QCOMPARE(settled.count(), 0);
        QCOMPARE(runToTheEnd(*spring).frames, 1);
        QCOMPARE(spring->value(), kFarAway);
        QVERIFY(ranWhileMoving);
        QCOMPARE(running.count(), 2);
        QCOMPARE(settled.count(), 1);
    }

    void aTargetThenASpeedSettlesOnce()
    {
        Motion::instance()->setReduced(true);
        for (const bool essential : {false, true}) {
            const auto spring = springOn(Feels::cover());
            spring->setProperty("essential", essential);
            QSignalSpy settled(spring.get(), &Spring::settled);
            spring->setTarget(kFarAway);
            spring->setSpeed(kFlick);
            runToTheEnd(*spring);
            QCOMPARE(spring->value(), kFarAway);
            QCOMPARE(settled.count(), 1);
        }
    }

    void aKickGoesNowhere()
    {
        Motion::instance()->setReduced(true);
        const auto spring = springOn(Feels::wobble());
        spring->setSpeed(kFlick);
        const Run run = runToTheEnd(*spring);
        QCOMPARE(run.furthest, 0);
        QCOMPARE(run.frames, 1);
    }

    void aFadeIsUntouched()
    {
        std::vector<double> off;
        std::vector<double> on;
        for (std::vector<double> *values : {&off, &on}) {
            Motion::instance()->setReduced(values == &on);
            const auto spring = springOn(Feels::fade());
            connect(spring.get(), &Spring::valueChanged, this,
                    [&] { values->push_back(spring->value()); });
            spring->setTarget(1);
            runToTheEnd(*spring);
        }
        QVERIFY(off.size() > 10);
        QCOMPARE(on, off);
    }

    void anEssentialSpringNeverPassesItsPlace_data()
    {
        QTest::addColumn<double>("speed");
        QTest::newRow("at rest") << 0.0;
        QTest::newRow("towards it") << kFlick;
        QTest::newRow("away from it") << -kFlick;
    }

    void anEssentialSpringNeverPassesItsPlace()
    {
        QFETCH(double, speed);
        Motion::instance()->setReduced(true);
        const auto spring = springOn(Feels::stretch());
        spring->setProperty("essential", true);
        spring->setTarget(kFarAway);
        spring->setSpeed(speed);
        const Run run = runToTheEnd(*spring);
        QCOMPARE(run.furthest, kFarAway);
        QCOMPARE(spring->value(), kFarAway);
        QVERIFY(run.frames > 10);
    }

    void aNewTargetFromTheHandlerIsReached()
    {
        Motion::instance()->setReduced(true);
        const auto spring = springOn(Feels::glide());
        QSignalSpy settled(spring.get(), &Spring::settled);
        connect(spring.get(), &Spring::valueChanged, this, [&] {
            if (spring->value() == kFarAway)
                spring->setTarget(2 * kFarAway);
        });
        spring->setTarget(kFarAway);
        QCOMPARE(runToTheEnd(*spring).frames, 2);
        QCOMPARE(spring->value(), 2 * kFarAway);
        QCOMPARE(settled.count(), 1);
    }

    void turnedOnHalfwayItLandsOnce()
    {
        const auto spring = springOn(Feels::enter());
        QSignalSpy settled(spring.get(), &Spring::settled);
        spring->setTarget(kFarAway);
        for (int i = 0; i < 5; ++i)
            spring->advance(kFrame);
        QVERIFY(spring->value() > 0 && spring->running());
        Motion::instance()->setReduced(true);
        QCOMPARE(runToTheEnd(*spring).frames, 1);
        QCOMPARE(spring->value(), kFarAway);
        QCOMPARE(settled.count(), 1);
    }

    void turnedOffHalfwayAFadeGoesOn()
    {
        Motion::instance()->setReduced(true);
        const auto spring = springOn(Feels::fade());
        QSignalSpy settled(spring.get(), &Spring::settled);
        spring->setTarget(1);
        for (int i = 0; i < 5; ++i)
            spring->advance(kFrame);
        Motion::instance()->setReduced(false);
        runToTheEnd(*spring);
        QCOMPARE(spring->value(), 1);
        QCOMPARE(settled.count(), 1);
    }

    void aCoastGoesAQuarterAsFar()
    {
        const auto shareOfSpeed = [this](bool reduced) {
            Motion::instance()->setReduced(reduced);
            Coast coast(m_window->contentItem());
            coast.follow(kFarAway);
            QTest::qSleep(5);
            coast.release(0);
            return coast.rest() / coast.speed();
        };
        const double off = shareOfSpeed(false);
        QCOMPARE(shareOfSpeed(true), off / 4);
    }

    void theBarTakesItsShapeAtOnceAndItsGroundFades()
    {
        Motion::instance()->setReduced(true);
        BarFaces bar(m_window->contentItem());
        const std::vector<QRectF> islands{QRectF(0, 0, 100, 30), QRectF(300, 0, 100, 30)};
        bar.setCorner(12);
        bar.setInset(8);
        bar.setSolid(false);
        bar.setGlass(0.4);
        bar.setShape(QStringLiteral("full"));
        bar.place(islands, 400, 30);
        bar.setShape(QStringLiteral("floating"));
        bar.setSolid(true);
        bar.place(islands, 400, 30);
        bar.advance(kFrame);
        QCOMPARE(bar.data(bar.index(0), bar.roleNames().key("shownX")).toDouble(), 8);
        QVERIFY(bar.ground() > 0.4 && bar.ground() < 1);
    }

    void aCoverIsDrawnInPlaceAndOnlyFades_data()
    {
        QTest::addColumn<bool>("reduced");
        QTest::addColumn<double>("progress");
        QTest::addColumn<double>("at");
        QTest::addColumn<double>("opacity");
        QTest::addColumn<bool>("fading");
        QTest::newRow("off, on its way") << false << 0.4 << 0.4 << 1.0 << false;
        QTest::newRow("off, past its end") << false << 1.1 << 1.1 << 1.0 << false;
        QTest::newRow("on, away") << true << 0.0 << 1.0 << 0.0 << false;
        QTest::newRow("on, on its way") << true << 0.4 << 1.0 << 0.4 << true;
        QTest::newRow("on, almost there") << true << 0.999 << 1.0 << 0.999 << true;
        QTest::newRow("on, there") << true << 1.0 << 1.0 << 1.0 << false;
        QTest::newRow("on, pulled past its end") << true << 1.1 << 1.0 << 1.0 << false;
        QTest::newRow("on, thrown back past its start") << true << -0.1 << 1.0 << 0.0 << false;
    }

    void aCoverIsDrawnInPlaceAndOnlyFades()
    {
        QFETCH(bool, reduced);
        QFETCH(double, progress);
        QQmlEngine engine;
        QQmlComponent component(&engine, "Mars", "CoverPose");
        const std::unique_ptr<QObject> pose(
            component.createWithInitialProperties({{"progress", progress}}));
        QVERIFY2(pose, qPrintable(component.errorString()));
        Motion::instance()->setReduced(reduced);
        QTEST(pose->property("at").toDouble(), "at");
        QTEST(pose->property("opacity").toDouble(), "opacity");
        QTEST(pose->property("fading").toBool(), "fading");
    }

    void theWindowsOwnFramesLandIt()
    {
        Motion::instance()->setReduced(true);
        const auto spring = springOn(Feels::enter());
        QSignalSpy settled(spring.get(), &Spring::settled);
        spring->setTarget(kFarAway);
        QTRY_COMPARE(settled.count(), 1);
        QCOMPARE(spring->value(), kFarAway);
        QVERIFY(!FrameClock::busy(m_window.get()));
    }
};

int main(int argc, char **argv)
{
    qputenv("QT_QPA_PLATFORM", "offscreen");
    qputenv("QT_QUICK_BACKEND", "software");
    QGuiApplication app(argc, argv);
    MotionCheck check;
    return QTest::qExec(&check, argc, argv);
}

#include "motioncheck.moc"
