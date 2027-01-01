#include <QElapsedTimer>
#include <QSignalSpy>
#include <QTest>

#include "enginecheck.h"

using namespace Qt::StringLiterals;

class RequestCheck : public EngineCheck
{
    Q_OBJECT
public:
    using EngineCheck::EngineCheck;

private Q_SLOTS:
    void arithmetic();
    void exactFormWithItsDecimal();
    void groupsTwelveSignificantDigits();
    void fixedFormatKeepsItsDecimals();
    void unbalancedBracket();
    void unknownWord();
    void runTogetherUnits();
    void divisionByZero();
    void commitSetsAns();
    void failedAndLiveRequestsLeaveAns();
    void staleLiveAnswerNeverShows();
    void liveLeavesARunningCommit();
    void newerCommitAbortsOlder();
    void angleChangesSine();
    void echoOnlyWhenItDiffers();
    void blanksAreEchoedNotCalculated();
};

void RequestCheck::arithmetic()
{
    QCOMPARE(committed(u"12*7+3"_s).result, u"87"_s);
    QCOMPARE(live(u"12*7+3"_s).result, u"87"_s);
}

void RequestCheck::exactFormWithItsDecimal()
{
    const Answer answer = committed(u"1/3+7/12"_s);
    QCOMPARE(answer.error, QString());
    QCOMPARE(answer.exact, u"11/12"_s);
    QCOMPARE(answer.result, u"0.916\u202f666\u202f666\u202f667"_s);
    QVERIFY(answer.approximate);
}

void RequestCheck::groupsTwelveSignificantDigits()
{
    QCOMPARE(committed(u"1234567"_s).result, u"1\u202f234\u202f567"_s);
    QCOMPARE(committed(u"2/3"_s).result, u"0.666\u202f666\u202f666\u202f667"_s);
}

void RequestCheck::fixedFormatKeepsItsDecimals()
{
    m_engine.setNumberFormat(Engine::NumberFormat::Fixed);
    m_engine.setDecimals(2);
    QCOMPARE(committed(u"2/3"_s).result, u"0.67"_s);
    QCOMPARE(committed(u"7"_s).result, u"7.00"_s);
    m_engine.setNumberFormat(Engine::NumberFormat::Normal);
}

void RequestCheck::unbalancedBracket()
{
    const Answer answer = committed(u"2*(3+4"_s);
    QCOMPARE(answer.error, u"missing closing bracket"_s);
    QCOMPARE(answer.errorPosition, 2);
    const Answer shown = live(u"2*(3+4"_s);
    QCOMPARE(shown.result, QString());
    QCOMPARE(shown.error, QString());
}

void RequestCheck::unknownWord()
{
    const Answer symbol = committed(u"2*foo"_s);
    QCOMPARE(symbol.error, u"unknown: foo"_s);
    QCOMPARE(symbol.errorPosition, 2);
    const Answer splitIntoUnits = committed(u"a+b"_s);
    QCOMPARE(splitIntoUnits.error, u"unknown: a"_s);
    QCOMPARE(splitIntoUnits.errorPosition, 0);
    QCOMPARE(committed(u"kWh"_s).error, u"unknown: kWh"_s);
}

void RequestCheck::runTogetherUnits()
{
    QCOMPARE(committed(u"5 kWh to J"_s).result, u"18\u202f000\u202f000\u202fJ"_s);
    QCOMPARE(committed(u"3 mAh"_s).result, u"10.8\u202fC"_s);
}

void RequestCheck::divisionByZero()
{
    QCOMPARE(committed(u"1/0"_s).error, u"division by zero"_s);
    QCOMPARE(committed(u"x/(2-2)"_s).error, u"division by zero"_s);
}

void RequestCheck::commitSetsAns()
{
    QCOMPARE(committed(u"12*7+3"_s).result, u"87"_s);
    QCOMPARE(committed(u"Ans+3"_s).result, u"90"_s);
    QCOMPARE(committed(u"Ans*2"_s).result, u"180"_s);
    QCOMPARE(committed(u"Ans"_s).result, u"180"_s);
}

void RequestCheck::failedAndLiveRequestsLeaveAns()
{
    QCOMPARE(committed(u"5"_s).result, u"5"_s);
    QCOMPARE(committed(u"1/0"_s).error, u"division by zero"_s);
    QCOMPARE(committed(u"2*(3+4"_s).error, u"missing closing bracket"_s);
    QCOMPARE(live(u"100"_s).result, u"100"_s);
    QCOMPARE(committed(u"Ans+1"_s).result, u"6"_s);
}

void RequestCheck::staleLiveAnswerNeverShows()
{
    m_engine.evaluate(kSlowExpression);
    QTest::qWait(kSlowUnderway);
    m_engine.evaluate(u"1+1"_s);
    QVERIFY(QTest::qWaitFor([&] { return m_engine.live().expression == u"1+1"_s; }, kAnswerWait));
    QCOMPARE(m_engine.live().result, u"2"_s);
    QTest::qWait(kSlowUnderway);
    QCOMPARE(m_engine.live().expression, u"1+1"_s);
    QCOMPARE(m_engine.live().result, u"2"_s);
    QCOMPARE(live(u"6+1"_s).result, u"7"_s);
    m_engine.evaluate(kSlowExpression);
    QTest::qWait(kSlowUnderway);
    m_engine.cancel();
    QTest::qWait(kSlowUnderway);
    QCOMPARE(m_engine.live().expression, u"6+1"_s);
    QCOMPARE(m_engine.live().result, u"7"_s);
    m_engine.evaluate(u"3+3"_s);
    m_engine.evaluate(u"4+4"_s);
    QVERIFY(QTest::qWaitFor([&] { return m_engine.live().expression == u"4+4"_s; }, kAnswerWait));
    QTest::qWait(kSlowUnderway);
    QCOMPARE(m_engine.live().result, u"8"_s);
}

void RequestCheck::liveLeavesARunningCommit()
{
    QSignalSpy answers(&m_engine, &Engine::committed);
    m_engine.commit(kSlowExpression);
    QTest::qWait(kSlowUnderway);
    m_engine.evaluate(u"1+1"_s);
    QTest::qWait(kSlowUnderway);
    QCOMPARE(answers.count(), 0);
    QElapsedTimer sinceCancel;
    sinceCancel.start();
    m_engine.cancel();
    QVERIFY(answers.wait(kAbortWithin));
    QVERIFY(sinceCancel.durationElapsed() < kAbortWithin);
    QCOMPARE(answers.takeFirst().at(0).value<Answer>().error, u"stopped"_s);
    QCOMPARE(live(u"1+2"_s).result, u"3"_s);
}

void RequestCheck::newerCommitAbortsOlder()
{
    QSignalSpy answers(&m_engine, &Engine::committed);
    m_engine.commit(kSlowExpression);
    QTest::qWait(kSlowUnderway);
    QElapsedTimer sinceNewer;
    sinceNewer.start();
    m_engine.commit(u"1+1"_s);
    QVERIFY(QTest::qWaitFor([&] { return answers.count() == 2; }, kAbortWithin));
    QVERIFY(sinceNewer.durationElapsed() < kAbortWithin);
    QCOMPARE(answers.at(0).at(0).value<Answer>().error, u"stopped"_s);
    QCOMPARE(answers.at(1).at(0).value<Answer>().result, u"2"_s);
}

void RequestCheck::angleChangesSine()
{
    m_engine.setAngle(Engine::Angle::Degrees);
    QCOMPARE(committed(u"sin(90)"_s).result, u"1"_s);
    m_engine.setAngle(Engine::Angle::Radians);
    QCOMPARE(committed(u"sin(90)"_s).result, u"0.893\u202f996\u202f663\u202f601"_s);
    m_engine.setAngle(Engine::Angle::Gradians);
    QCOMPARE(committed(u"sin(100)"_s).result, u"1"_s);
    QCOMPARE(committed(u"sin(50)"_s).result, u"0.707\u202f106\u202f781\u202f187"_s);
    m_engine.setAngle(Engine::Angle::Degrees);
    QCOMPARE(committed(u"sin(30)"_s).result, u"0.5"_s);
}

void RequestCheck::echoOnlyWhenItDiffers()
{
    QCOMPARE(committed(u"1/3+2"_s).tex, u"\\frac{1}{3}+2"_s);
    QCOMPARE(committed(u"12*7+3"_s).tex, QString());
}

void RequestCheck::blanksAreEchoedNotCalculated()
{
    const QString integral = u"integrate(▢; ▢; ▢)"_s;
    const QString drawn = u"\\int_{\\square }^{\\square } \\square \\,\\mathrm{d}x"_s;
    const Answer shown = live(integral);
    QCOMPARE(shown.tex, drawn);
    QCOMPARE(shown.result, QString());
    const Answer answer = committed(u"2+▢"_s);
    QCOMPARE(answer.error, u"empty blank"_s);
    QCOMPARE(answer.errorPosition, 2);
    QCOMPARE(answer.result, QString());
}

std::unique_ptr<QObject> requestCheck(Engine &engine)
{
    return std::make_unique<RequestCheck>(engine);
}

#include "requestcheck.moc"
