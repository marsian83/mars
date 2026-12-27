#include <QQmlComponent>
#include <QQmlEngine>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

QVariantMap named(const QString &name)
{
    return {{u"name"_s, name}};
}

QVariantMap appOf(const QString &id, const QString &name, const QString &package)
{
    return {{u"id"_s, id}, {u"name"_s, name}, {u"package"_s, package}, {u"removable"_s, true}};
}

QVariantMap planOf(const QStringList &packages, double delta)
{
    QVariantList rows;
    for (const QString &package : packages)
        rows.append(named(package));
    return {{u"plan"_s, QVariantMap{{u"id"_s, u"plan"_s},
                                    {u"kind"_s, u"packages"_s},
                                    {u"packages"_s, rows},
                                    {u"installed_delta"_s, delta}}}};
}

const QVariantMap started{{u"job"_s, u"job-1"_s}};

}

class RemovalCheck : public QObject
{
    Q_OBJECT
private Q_SLOTS:
    void init()
    {
        core = engine.singletonInstance<QObject *>(u"Mars"_s, u"Core"_s);
        core->setProperty("verbs", QStringList());
        core->setProperty("waiting", QVariantList());
        core->setProperty("job", QVariantMap());
        QQmlComponent component(&engine, u"Mars"_s, u"Scene"_s);
        scene.reset(component.create());
        QVERIFY2(scene, qPrintable(component.errorString()));
        removal = scene->property("removal").value<QObject *>();
        flow = scene->property("flow").value<QObject *>();
        menu = scene->property("menu").value<QObject *>();
        extensions = scene->property("extensions").value<QObject *>();
    }

    void aQuickPlanAndItsQuestionTurnNothing()
    {
        press();
        answer(planOf({u"atlas"_s}, -5));
        QVERIFY(asks());
        QTest::qWait(slowMs);
        QVERIFY(asks());
        QCOMPARE(ringChanges(), 0);
        QVERIFY(removal->property("blocked").toString().isEmpty());
    }

    void onlyASlowPlanTurnsUntilTheQuestionOpens()
    {
        press();
        QVERIFY(!turns());
        QTRY_VERIFY(turns());
        answer(planOf({u"atlas"_s}, -5));
        QVERIFY(asks());
        QVERIFY(!turns());
    }

    void aSecondPressWhilePlanningAsksNothing()
    {
        press();
        press();
        QCOMPARE(verbs(), QStringList{u"store.plan"_s});
        QVERIFY(removal->property("blocked").toString().isEmpty());
    }

    void cancelLeavesNoTrace()
    {
        press();
        answer(planOf({u"atlas"_s}, -5));
        settle(false);
        QTest::qWait(slowMs);
        QCOMPARE(ringChanges(), 0);
        QVERIFY(removal->property("asked").isNull());
        QCOMPARE(verbs(), QStringList{u"store.plan"_s});
        press();
        QCOMPARE(verbs().size(), 2);
    }

    void onceAgreedItTurnsUntilTheAppIsGone()
    {
        press();
        answer(planOf({u"atlas"_s}, -5));
        settle(true);
        QVERIFY(turns());
        answer(planOf({u"atlas"_s}, -5));
        QVERIFY(turns());
        QCOMPARE(verbs().constLast(), u"store.run"_s);
        answer(started);
        setJob(u"download"_s);
        QVERIFY(turns());
        setJob(u"done"_s);
        QVERIFY(turns());
        QCOMPARE(ringChanges(), 1);
        scene->setProperty("listed", QVariantList{appOf(u"b"_s, u"Bolt"_s, u"bolt"_s)});
        QVERIFY(!turns());
        QTRY_VERIFY(removal->property("asked").isNull());
    }

    void aCancelledJobStopsIt()
    {
        press();
        answer(planOf({u"atlas"_s}, -5));
        settle(true);
        answer(planOf({u"atlas"_s}, -5));
        answer(started);
        setJob(u"download"_s);
        setJob(u"canceled"_s);
        QVERIFY(!turns());
        QVERIFY(removal->property("asked").isNull());
    }

    void anotherListAsksAgainAndStandsStill()
    {
        press();
        answer(planOf({u"atlas"_s}, -5));
        settle(true);
        answer(planOf({u"atlas"_s, u"bolt"_s}, -9));
        QVERIFY(asks());
        QVERIFY(!turns());
    }

    void anotherAppsPageTakesTheQuestionBack()
    {
        press();
        answer(planOf({u"atlas"_s}, -5));
        scene->setProperty("app", appOf(u"b"_s, u"Bolt"_s, u"bolt"_s));
        QVERIFY(!asks());
        QCOMPARE(ringChanges(), 0);
        QVERIFY(removal->property("blocked").toString().isEmpty());
    }

    void anotherAppWaitsOnlyForWhatWasAgreed()
    {
        press();
        answer(planOf({u"atlas"_s}, -5));
        settle(true);
        scene->setProperty("app", appOf(u"b"_s, u"Bolt"_s, u"bolt"_s));
        QVERIFY(!turns());
        QCOMPARE(removal->property("blocked").toString(), u"Another app is being removed"_s);
    }

    void theQuestionNeverOpensOnAnotherAppsPage()
    {
        press();
        answer(planOf({u"atlas"_s}, -5));
        settle(true);
        scene->setProperty("app", appOf(u"b"_s, u"Bolt"_s, u"bolt"_s));
        answer(planOf({u"atlas"_s, u"bolt"_s}, -9));
        QVERIFY(!asks());
        QVERIFY(removal->property("asked").isNull());
    }

    void partsCountBesideAppsOfOnePackage()
    {
        scene->setProperty("listed", QVariantList{appOf(u"a"_s, u"Atlas"_s, u"atlas"_s),
                                                  appOf(u"m"_s, u"Maps"_s, u"atlas"_s)});
        press();
        answer(planOf({u"atlas"_s, u"libatlas"_s}, -5));
        QCOMPARE(
            menu->property("heading").toString(),
            u"Remove Atlas? Maps goes too. This frees 5 B, including parts only they use. Your files and their settings stay."_s);
    }

    void theQuestionSaysWhatElseIsCounted_data()
    {
        QTest::addColumn<QStringList>("packages");
        QTest::addColumn<QString>("question");
        QTest::newRow("alone")
            << QStringList{u"atlas"_s}
            << u"Remove Atlas? This frees 5 B. Your files and its settings stay."_s;
        QTest::newRow("parts")
            << QStringList{u"atlas"_s, u"libatlas"_s}
            << u"Remove Atlas? This frees 5 B, including parts only it uses. Your files and its settings stay."_s;
        QTest::newRow("app")
            << QStringList{u"atlas"_s, u"bolt"_s}
            << u"Remove Atlas? Bolt goes too. This frees 5 B. Your files and their settings stay."_s;
        QTest::newRow("app and parts")
            << QStringList{u"atlas"_s, u"bolt"_s, u"libbolt"_s}
            << u"Remove Atlas? Bolt goes too. This frees 5 B, including parts only they use. Your files and their settings stay."_s;
    }

    void theQuestionSaysWhatElseIsCounted()
    {
        QFETCH(QStringList, packages);
        QFETCH(QString, question);
        press();
        answer(planOf(packages, -5));
        QCOMPARE(menu->property("heading").toString(), question);
    }

    void anExtensionPutInFromElsewhereLeavesTheOthersFree()
    {
        setExtensionJob(u"download"_s);
        QVERIFY(extensionTurns(u"notes"_s, u"Notes"_s));
        QVERIFY(!extensionTurns(u"maps"_s, u"Maps"_s));
        setExtensionJob(u"done"_s);
        QVERIFY(!extensions->property("turns").toBool());
        QVERIFY(!extensions->property("busy").toBool());
    }

    void anotherExtensionsJobLeavesTheAskedOneAlone()
    {
        QVERIFY(QMetaObject::invokeMethod(extensions, "get", u"maps"_s, u"Maps"_s));
        setExtensionJob(u"download"_s);
        QVERIFY(!extensionTurns(u"maps"_s, u"Maps"_s));
        setExtensionJob(u"done"_s);
        QCOMPARE(extensions->property("asked").toString(), u"maps"_s);
        QVERIFY(!extensions->property("ended").toBool());
    }

    void anInstallStandsStillWhileAnyQuestionIsOpen()
    {
        QVariantMap reply = planOf({u"atlas"_s}, 5);
        QVariantMap plan = reply.value(u"plan"_s).toMap();
        plan.insert(u"news"_s, QVariantList{named(u"note"_s)});
        plan.insert(u"first_aur"_s, QVariantList{named(u"atlas"_s)});
        plan.insert(u"ends_holds"_s, true);
        QVERIFY(QMetaObject::invokeMethod(flow, "ask", u"install"_s, u"a"_s));
        QTRY_VERIFY(flowTurns());
        answer({{u"plan"_s, plan}});
        QVERIFY(!flowTurns());
        QVERIFY(QMetaObject::invokeMethod(part(u"holds"_s), "finish", true));
        QVERIFY(part(u"plan"_s)->property("isOpen").toBool());
        QVERIFY(!flowTurns());
        QVERIFY(QMetaObject::invokeMethod(part(u"plan"_s), "continued"));
        QVERIFY(part(u"aur"_s)->property("isOpen").toBool());
        QVERIFY(!flowTurns());
        QVERIFY(QMetaObject::invokeMethod(part(u"aur"_s), "continued"));
        QVERIFY(flowTurns());
        answer({{u"msg"_s, u"busy"_s}}, false);
        QVERIFY(!flowTurns());
        QVERIFY(QMetaObject::invokeMethod(part(u"aur"_s), "dismiss"));
        QVERIFY(!flowTurns());
    }

    void aPlanThatFailsStandsStill()
    {
        press();
        QTRY_VERIFY(turns());
        answer({{u"msg"_s, u"no"_s}}, false);
        QVERIFY(!turns());
    }

private:
    void press() { QVERIFY(QMetaObject::invokeMethod(scene.get(), "press")); }
    void answer(const QVariantMap &reply, bool ok = true)
    {
        QVERIFY(QMetaObject::invokeMethod(core, "answer", ok, QVariant(reply)));
    }
    void settle(bool confirmed) { QVERIFY(QMetaObject::invokeMethod(menu, "settle", confirmed)); }
    void setJob(const QString &stage)
    {
        core->setProperty("job", QVariantMap{{u"id"_s, u"job-1"_s},
                                             {u"kind"_s, u"remove"_s},
                                             {u"title"_s, u"Atlas"_s},
                                             {u"stage"_s, stage}});
    }
    void setExtensionJob(const QString &stage)
    {
        core->setProperty("job", QVariantMap{{u"id"_s, u"job-2"_s},
                                             {u"kind"_s, u"install"_s},
                                             {u"title"_s, u"Notes"_s},
                                             {u"apps"_s, QStringList{u"pkg:notes"_s}},
                                             {u"stage"_s, stage}});
    }
    bool extensionTurns(const QString &package, const QString &name) const
    {
        bool turning = false;
        QMetaObject::invokeMethod(extensions, "turnsFor", qReturnArg(turning), package, name);
        return turning;
    }
    QObject *part(const QString &kind) const
    {
        QObject *found = nullptr;
        QMetaObject::invokeMethod(scene.get(), "partOf", qReturnArg(found), kind);
        return found;
    }
    bool asks() const { return menu->property("asks").toBool(); }
    bool turns() const { return removal->property("working").toBool(); }
    bool flowTurns() const { return flow->property("turns").toBool(); }
    int ringChanges() const { return scene->property("ringChanges").toInt(); }
    QStringList verbs() const { return core->property("verbs").toStringList(); }

    static constexpr int slowMs = 120;
    QQmlEngine engine;
    std::unique_ptr<QObject> scene;
    QObject *removal = nullptr;
    QObject *flow = nullptr;
    QObject *menu = nullptr;
    QObject *extensions = nullptr;
    QObject *core = nullptr;
};

QTEST_MAIN(RemovalCheck)

#include "removalcheck.moc"
