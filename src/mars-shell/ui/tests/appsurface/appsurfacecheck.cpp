#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QtTest/QtTest>

#include <memory>

using namespace Qt::StringLiterals;

class AppSurfaceCheck : public QObject
{
    Q_OBJECT

public:
    static void initMain() { qputenv("QT_QPA_PLATFORM", "offscreen"); }

private Q_SLOTS:
    void anAsynchronousItemWaitsForFramesOnlyWhenAsked_data();
    void anAsynchronousItemWaitsForFramesOnlyWhenAsked();
};

void AppSurfaceCheck::anAsynchronousItemWaitsForFramesOnlyWhenAsked_data()
{
    QTest::addColumn<bool>("incubatesInFrames");
    QTest::addColumn<int>("statusAtOnce");

    constexpr int kReady = 1;
    constexpr int kLoading = 2;
    QTest::newRow("asked") << true << kLoading;
    QTest::newRow("not asked") << false << kReady;
}

void AppSurfaceCheck::anAsynchronousItemWaitsForFramesOnlyWhenAsked()
{
    QFETCH(bool, incubatesInFrames);
    QFETCH(int, statusAtOnce);

    QQmlEngine engine;
    QQmlComponent component(&engine);
    component.loadFromModule(u"Mars"_s, u"Surface"_s);
    const std::unique_ptr<QObject> surface(
        component.createWithInitialProperties({{u"incubatesInFrames"_s, incubatesInFrames}}));
    QVERIFY2(surface, qPrintable(component.errorString()));
    QQuickItem *later = surface->findChild<QQuickItem *>(u"later"_s);
    QVERIFY(later);

    later->setProperty("active", true);
    QCOMPARE(later->property("status").toInt(), statusAtOnce);
    QTRY_VERIFY(later->property("item").value<QQuickItem *>());
}

QTEST_MAIN(AppSurfaceCheck)

#include "appsurfacecheck.moc"
