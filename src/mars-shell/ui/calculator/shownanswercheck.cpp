#include <QTest>

#include "shownanswer.h"
#include "windowcheck.h"

using namespace Qt::StringLiterals;

namespace {

const QString kDecimal = u"0.916 666 666 667"_s;
const QString kFraction = u"11/12"_s;

}

class ShownAnswerCheck : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void resultAlone();
    void exactFormLeadsWithItsDecimal();
    void swappedDecimalLeads();
    void exactFormSameAsResultIsShownOnce();
    void nothingToShow();
    void fullFormKeepsTheGroupingAndNeverSwaps();
    void copiesWithoutGrouping();
    void copiesEveryOtherSpace_data();
    void copiesEveryOtherSpace();
};

void ShownAnswerCheck::resultAlone()
{
    const ShownAnswer shown = shownAnswer(u"87"_s, {}, true);
    QCOMPARE(shown.lead, u"87"_s);
    QCOMPARE(shown.other, QString());
    QCOMPARE(shown.full, u"87"_s);
    QCOMPARE(shown.clipboardText, u"87"_s);
}

void ShownAnswerCheck::exactFormLeadsWithItsDecimal()
{
    const ShownAnswer shown = shownAnswer(kDecimal, kFraction, true);
    QCOMPARE(shown.lead, kFraction);
    QCOMPARE(shown.other, kDecimal + u" ≈"_s);
    QCOMPARE(shown.full, u"11/12 ≈ "_s + kDecimal);
}

void ShownAnswerCheck::swappedDecimalLeads()
{
    const ShownAnswer shown = shownAnswer(kDecimal, kFraction, false);
    QCOMPARE(shown.lead, kDecimal);
    QCOMPARE(shown.other, u"11/12 ≈"_s);
    QCOMPARE(shown.full, u"11/12 ≈ "_s + kDecimal);
}

void ShownAnswerCheck::exactFormSameAsResultIsShownOnce()
{
    const ShownAnswer shown = shownAnswer(u"1/2"_s, u"1/2"_s, true);
    QCOMPARE(shown.lead, u"1/2"_s);
    QCOMPARE(shown.other, QString());
    QCOMPARE(shown.full, u"1/2"_s);
}

void ShownAnswerCheck::nothingToShow()
{
    QCOMPARE(shownAnswer({}, {}, true), ShownAnswer());
}

void ShownAnswerCheck::fullFormKeepsTheGroupingAndNeverSwaps()
{
    const QString grouped = u"0.916\u202F666\u202F666\u202F667"_s;
    QCOMPARE(shownAnswer(grouped, kFraction, true).full, u"11/12 ≈ "_s + grouped);
    QCOMPARE(shownAnswer(grouped, kFraction, false).full, u"11/12 ≈ "_s + grouped);
    QCOMPARE(shownAnswer(u"1\u202F234"_s, {}, false).lead, u"1\u202F234"_s);
}

void ShownAnswerCheck::copiesWithoutGrouping()
{
    QCOMPARE(shownAnswer(u"1 234 567"_s, {}, true).clipboardText, u"1234567"_s);
    QCOMPARE(shownAnswer(kDecimal, kFraction, true).clipboardText, kFraction);
    QCOMPARE(shownAnswer(kDecimal, kFraction, false).clipboardText, u"0.916666666667"_s);
    const QString engineGrouped = u"0.916\u202F666\u202F666\u202F667"_s;
    QCOMPARE(shownAnswer(engineGrouped, kFraction, false).clipboardText, u"0.916666666667"_s);
    QCOMPARE(shownAnswer(u"12\u202F345\u202F678"_s, {}, true).clipboardText, u"12345678"_s);
    QCOMPARE(shownAnswer(u"12\u2009345"_s, {}, true).clipboardText, u"12345"_s);
    QCOMPARE(shownAnswer(u"12\u00A0345"_s, {}, true).clipboardText, u"12345"_s);
}

void ShownAnswerCheck::copiesEveryOtherSpace_data()
{
    QTest::addColumn<QString>("result");
    QTest::addColumn<QString>("copied");

    QTest::newRow("matrix") << u"[19  22; 43  50]"_s << u"[19  22; 43  50]"_s;
    QTest::newRow("matrix of grouped numbers")
        << u"[(1\u202F000)  (2\u202F000)]"_s << u"[(1000)  (2000)]"_s;
    QTest::newRow("matrix of fractions") << u"[1/3 1/2;1 2]"_s << u"[1/3 1/2;1 2]"_s;
    QTest::newRow("roots of an equation") << u"x = 3 or x = 2"_s << u"x = 3 or x = 2"_s;
    QTest::newRow("mixed number") << u"1 + 3/4"_s << u"1 + 3/4"_s;
    QTest::newRow("unit") << u"1\u202F234.5\u202Fcm"_s << u"1234.5 cm"_s;
    QTest::newRow("binary") << u"0000 0101"_s << u"00000101"_s;
}

void ShownAnswerCheck::copiesEveryOtherSpace()
{
    QFETCH(QString, result);
    QFETCH(QString, copied);
    QCOMPARE(shownAnswer(result, {}, true).clipboardText, copied);
}

std::unique_ptr<QObject> shownAnswerCheck()
{
    return std::make_unique<ShownAnswerCheck>();
}

#include "shownanswercheck.moc"
