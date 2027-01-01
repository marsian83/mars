#include <QFontMetricsF>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <cmath>
#include <memory>

#include "core/rowmodel.h"
#include "motion/motion.h"
#include "motion/spring.h"

using namespace Qt::StringLiterals;

void qml_register_types_Mars();

namespace {

constexpr int kMany = 20;
constexpr int kMargin = 5;
constexpr int kLabelPad = 1;
constexpr int kMinSlot = 9;
constexpr int kActiveExtra = 46;
constexpr int kLargerText = 18;
constexpr double kSamePlace = 0.01;

QVariantMap workspace(int number, const QString &label, bool active)
{
    return {{u"id"_s, QString::number(number)},
            {u"label"_s, label},
            {u"empty"_s, false},
            {u"active"_s, active}};
}

QVariantMap insertion(int at, const QVariantMap &row)
{
    return {{u"op"_s, u"insert"_s}, {u"at"_s, at}, {u"rows"_s, QVariantList{row}}};
}

QVariantMap removal(int at)
{
    return {{u"op"_s, u"remove"_s}, {u"at"_s, at}};
}

QVariantMap activity(int at, int number, bool active)
{
    return {{u"op"_s, u"update"_s},
            {u"at"_s, at},
            {u"id"_s, QString::number(number)},
            {u"set"_s, QVariantMap{{u"active"_s, active}}}};
}

}

class WorkspacesCheck : public QObject
{
    Q_OBJECT

    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    RowModel m_rows;
    QQuickItem *m_strip = nullptr;
    QStringList m_misplaced;
    int m_movingFrames = 0;

    QObject *tokens() const { return m_engine->singletonInstance<QObject *>("Mars", "Tokens"); }

    int labelsLookedAt() const
    {
        int times = 0;
        QMetaObject::invokeMethod(tokens(), "timesAsked", Q_RETURN_ARG(int, times));
        return times;
    }

    QList<QQuickItem *> labels() const
    {
        QList<QQuickItem *> found;
        for (QQuickItem *item : m_strip->childItems())
            if (item->property("row").isValid())
                found.append(item);
        std::sort(found.begin(), found.end(),
                  [](QQuickItem *a, QQuickItem *b) { return a->x() < b->x(); });
        return found;
    }

    double widening(const QQuickItem *label, const char *property) const
    {
        const QString id = label->property("row").toMap().value(u"id"_s).toString();
        const QJSValue springs = m_engine->toScriptValue(m_strip->property("widenings"));
        return springs.property(id).toQObject()->property(property).toDouble();
    }

    static double slotWidth(const QQuickItem *label, double widened)
    {
        const QFontMetricsF metrics(label->property("font").value<QFont>());
        const double text =
            std::ceil(metrics.horizontalAdvance(label->property("text").toString()));
        return std::max<double>(kMinSlot, text + 2 * kLabelPad) + kActiveExtra * widened;
    }

    void lookForMisplaced()
    {
        const auto shown = labels();
        double settledTotal = 0;
        for (const QQuickItem *label : shown) {
            settledTotal += slotWidth(label, widening(label, "target")) + 2 * kMargin;
            if (widening(label, "value") != widening(label, "target"))
                ++m_movingFrames;
        }
        double slotStart = (m_strip->width() - settledTotal) / 2;
        for (const QQuickItem *label : shown) {
            const double width = slotWidth(label, widening(label, "value"));
            const double centre = slotStart + kMargin + width / 2;
            const double drawn = label->x() + label->implicitWidth() / 2;
            if (std::abs(centre - drawn) > kSamePlace)
                m_misplaced.append(u"%1 at %2, not %3"_s.arg(label->property("text").toString())
                                       .arg(drawn)
                                       .arg(centre));
            slotStart += width + 2 * kMargin;
        }
    }

    void lookAtThePill() const
    {
        const auto shown = labels();
        const auto active = std::find_if(shown.cbegin(), shown.cend(), [](const QQuickItem *label) {
            return label->property("row").toMap().value(u"active"_s).toBool();
        });
        QVERIFY(active != shown.cend());
        const double middle =
            (*active)->x() + (*active)->implicitWidth() / 2 - m_strip->width() / 2;
        const double width = slotWidth(*active, 1);
        int pills = 0;
        for (const QQuickItem *item : m_strip->childItems()) {
            if (!item->property("leftEdge").isValid())
                continue;
            ++pills;
            QCOMPARE(item->property("leftEdge").toDouble(), middle - width / 2);
            QCOMPARE(item->property("rightEdge").toDouble(), middle + width / 2);
        }
        QCOMPARE(pills, 1);
    }

    bool resting() const
    {
        const auto shown = labels();
        return std::all_of(shown.cbegin(), shown.cend(),
                           [this](const QQuickItem *label) { return !widening(label, "running"); });
    }

    void fill(int count)
    {
        static const QStringList named = {u"mail"_s, u"icon-code"_s, u"icon-mars"_s, u"作業場"_s};
        QVariantList rows;
        for (int number = 1; number <= count; ++number)
            rows.append(workspace(
                number, number <= named.size() ? named.at(number - 1) : QString::number(number),
                number == 1));
        m_rows.reset(rows);
        QTRY_VERIFY(resting());
        m_misplaced.clear();
        m_movingFrames = 0;
    }

    void switchTo(int from, int to)
    {
        m_rows.apply({activity(from - 1, from, false), activity(to - 1, to, true)});
    }

private Q_SLOTS:
    void init()
    {
        m_engine = std::make_unique<QQmlEngine>();
        QQmlComponent component(m_engine.get());
        component.setData("import QtQuick\nimport Mars\nWorkspaces { width: implicitWidth; height: "
                          "implicitHeight }",
                          {});
        auto strip =
            component.createWithInitialProperties({{u"slots"_s, QVariant::fromValue(&m_rows)}});
        QVERIFY2(strip, qPrintable(component.errorString()));
        m_strip = qobject_cast<QQuickItem *>(strip);
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1200, 40);
        m_strip->setParent(m_window.get());
        m_strip->setParentItem(m_window->contentItem());
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
        QTest::qWait(50);
        connect(
            m_window.get(), &QQuickWindow::beforeSynchronizing, this,
            [this] { lookForMisplaced(); }, Qt::DirectConnection);
    }

    void cleanup()
    {
        m_window.reset();
        m_engine.reset();
        m_rows.reset({});
    }

    void aSwitchLooksAtEachLabelNoMoreThanAFewTimes()
    {
        fill(kMany);
        const int before = labelsLookedAt();
        switchTo(1, 9);
        QTRY_VERIFY(resting());
        QVERIFY(m_movingFrames > kMany);
        QVERIFY2(labelsLookedAt() - before <= 10 * kMany,
                 qPrintable(u"looked at a label %1 times"_s.arg(labelsLookedAt() - before)));
    }

    void everyLabelIsInTheMiddleOfItsSlotInEveryFrame()
    {
        fill(kMany);
        switchTo(1, 2);
        QTest::qWait(60);
        switchTo(2, 12);
        QTest::qWait(60);
        switchTo(12, 3);
        QTRY_VERIFY(resting());
        QVERIFY(m_movingFrames > 0);
        QCOMPARE(m_misplaced, QStringList());
    }

    void aWorkspaceComesAndGoesDuringTheMovement()
    {
        fill(5);
        switchTo(1, 5);
        QTest::qWait(60);
        m_rows.apply({insertion(2, workspace(kMany, u"a new and long name"_s, false))});
        QTest::qWait(60);
        m_rows.apply({removal(0)});
        QTRY_VERIFY(resting());
        QCOMPARE(labels().size(), 5);
        QCOMPARE(m_misplaced, QStringList());
    }

    void aNewTextSizeIsFollowedAtOnce()
    {
        fill(5);
        const double before = m_strip->implicitWidth();
        switchTo(1, 4);
        QTest::qWait(60);
        tokens()->setProperty("barText", kLargerText);
        QTRY_VERIFY(resting());
        QVERIFY(m_strip->implicitWidth() > before);
        QCOMPARE(m_misplaced, QStringList());
        QTRY_VERIFY(!FrameClock::springsMoving(m_window.get()));
        lookAtThePill();
    }
};

int main(int argc, char *argv[])
{
    qputenv("QT_QPA_PLATFORM", "offscreen");
    qputenv("QT_QUICK_BACKEND", "software");
    qputenv("QSG_RENDER_LOOP", "basic");
    qml_register_types_Mars();
    WorkspacesCheck check;
    QTEST_SET_MAIN_SOURCE_PATH
    QGuiApplication app(argc, argv);
    return QTest::qExec(&check, argc, argv);
}

#include "workspacescheck.moc"
