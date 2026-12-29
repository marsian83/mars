#include <QQmlEngine>
#include <QQmlIncubationController>
#include <QQuickItem>
#include <QQuickView>
#include <QtTest/QtTest>

#include <memory>

using namespace Qt::StringLiterals;

namespace {

const QStringList kCards = {u"mediaCard"_s, u"wifiCard"_s, u"noteCard"_s};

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

QVariantMap screenProperties()
{
    return {{u"width"_s, 1600},
            {u"height"_s, 900},
            {u"connector"_s, u"A-1"_s},
            {u"wallpaper"_s, QVariantMap()},
            {u"recolour"_s, false},
            {u"colours"_s, QStringList()},
            {u"strength"_s, 0.5},
            {u"panel"_s, u"none"_s},
            {u"scheme"_s, QVariantMap{{u"id"_s, QString()}}}};
}

QVariantMap sectionProperties()
{
    return {{u"width"_s, 900},
            {u"previewHeight"_s, 300},
            {u"title"_s, u"Theme"_s},
            {u"glyph"_s, u""_s},
            {u"scheme"_s, QVariantMap{{u"id"_s, QString()}}},
            {u"accentRole"_s, u""_s},
            {u"colours"_s, QStringList()},
            {u"wallpaper"_s, QVariantMap()},
            {u"recolour"_s, false},
            {u"strength"_s, 0.5},
            {u"savedTheme"_s, QVariantMap()},
            {u"savedWallpaper"_s, QVariantMap()},
            {u"savedScheme"_s, QVariantMap()}};
}

}

class PreviewCardsCheck : public QObject
{
    Q_OBJECT

public:
    static void initMain() { qputenv("QT_QPA_PLATFORM", "offscreen"); }

private Q_SLOTS:
    void aPreviewWithNoPanelPickedBuildsNoCard();
    void aPickedPanelHasItsCardAndItsSizeAtOnce();
    void aCardStaysAfterItsPanelIsLeft();
    void aPanelPickedWhileItsCardIsBeingBuiltHasItAtOnce();
    void theSettingsPreviewGetsItsCardsAfterTheFirstFrame();

private:
    std::unique_ptr<QQuickView> view(const QString &type, const QVariantMap &properties);
};

std::unique_ptr<QQuickView> PreviewCardsCheck::view(const QString &type,
                                                    const QVariantMap &properties)
{
    auto made = std::make_unique<QQuickView>();
    made->setInitialProperties(properties);
    made->loadFromModule(u"Mars"_s, type);
    made->resize(1600, 900);
    return made;
}

void PreviewCardsCheck::aPreviewWithNoPanelPickedBuildsNoCard()
{
    const auto shown = view(u"PreviewScreen"_s, screenProperties());
    QVERIFY(shown->rootObject());
    shown->show();
    QVERIFY(QTest::qWaitForWindowExposed(shown.get()));
    QTest::qWait(200);
    for (const QString &card : kCards)
        QVERIFY2(!namedIn(shown->rootObject(), card), qPrintable(card));
}

void PreviewCardsCheck::aPickedPanelHasItsCardAndItsSizeAtOnce()
{
    const auto shown = view(u"PreviewScreen"_s, screenProperties());
    QQuickItem *screen = shown->rootObject();
    QVERIFY(screen);
    const QList<std::pair<QString, QSizeF>> panels = {
        {u"music"_s, {320, 180}}, {u"wifi"_s, {300, 400}}, {u"notif"_s, {360, 90}}};
    for (const auto &[panel, size] : panels) {
        screen->setProperty("panel", panel);
        QCOMPARE(screen->property("panelRect").toRectF().size(), size);
    }
    QQuickItem *wifi = namedIn(screen, u"wifiCard"_s);
    QVERIFY(wifi);
    QCOMPARE(wifi->property("following").toBool(), false);
    screen->setProperty("panel", u"wifi"_s);
    QCOMPARE(wifi->property("following").toBool(), true);

    const auto fresh = view(u"PreviewScreen"_s, screenProperties());
    fresh->rootObject()->setProperty("panel", u"music"_s);
    QQuickItem *media = namedIn(fresh->rootObject(), u"mediaCard"_s);
    QVERIFY(media);
    QCOMPARE(media->property("turnedOn").toInt(), 1);
}

void PreviewCardsCheck::aCardStaysAfterItsPanelIsLeft()
{
    const auto shown = view(u"PreviewScreen"_s, screenProperties());
    QQuickItem *screen = shown->rootObject();
    QVERIFY(screen);
    screen->setProperty("panel", u"wifi"_s);
    QQuickItem *wifi = namedIn(screen, u"wifiCard"_s);
    screen->setProperty("panel", u"none"_s);
    QCOMPARE(namedIn(screen, u"wifiCard"_s), wifi);
}

void PreviewCardsCheck::aPanelPickedWhileItsCardIsBeingBuiltHasItAtOnce()
{
    QQmlIncubationController neverRun;
    const auto shown = view(u"PreviewScreen"_s, screenProperties());
    QQuickItem *screen = shown->rootObject();
    QVERIFY(screen);
    shown->engine()->setIncubationController(&neverRun);
    screen->setProperty("cardsAhead", true);
    QCOMPARE(neverRun.incubatingObjectCount(), kCards.size());
    QVERIFY(!namedIn(screen, u"wifiCard"_s));

    screen->setProperty("panel", u"wifi"_s);
    QQuickItem *wifi = namedIn(screen, u"wifiCard"_s);
    QVERIFY(wifi);
    QCOMPARE(screen->property("panelRect").toRectF().size(), QSizeF(300, 400));
    QCOMPARE(wifi->property("turnedOn").toInt(), 1);
    QCOMPARE(neverRun.incubatingObjectCount(), kCards.size() - 1);
}

void PreviewCardsCheck::theSettingsPreviewGetsItsCardsAfterTheFirstFrame()
{
    const auto shown = view(u"PreviewSection"_s, sectionProperties());
    QQuickItem *section = shown->rootObject();
    QVERIFY(section);
    for (const QString &card : kCards)
        QVERIFY2(!namedIn(section, card), qPrintable(card));
    shown->show();
    for (const QString &card : kCards)
        QTRY_VERIFY2(namedIn(section, card), qPrintable(card));
}

QTEST_MAIN(PreviewCardsCheck)

#include "previewcardscheck.moc"
