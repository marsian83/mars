#include <QTest>

#include "edits.h"
#include "fielddrawing.h"
#include "windowcheck.h"

using namespace Qt::StringLiterals;

namespace {

QString drawnAfter(const QString &before, const TextChange &change)
{
    TextField field = fieldDrawn(before);
    field.text.replace(change.from, change.to - change.from, change.text);
    field.selectionStart = change.selectionStart;
    field.selectionEnd = change.selectionEnd;
    return drawn(field);
}

}

class EditCheck : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void insertsAtTheCaret_data();
    void insertsAtTheCaret();
    void afterEquals_data();
    void afterEquals();
    void backspace_data();
    void backspace();
    void backspaceAtTheStartDoesNothing();
    void tabMovesBetweenBlanks_data();
    void tabMovesBetweenBlanks();
    void tabWithoutBlanksDoesNothing();
    void flipsTheSignOfTheNumberBeforeTheCaret_data();
    void flipsTheSignOfTheNumberBeforeTheCaret();
    void clearingEmptiesTheLine();
    void pasteDropsGrouping_data();
    void pasteDropsGrouping();
    void matrixFunctions_data();
    void matrixFunctions();
    void valueToStore_data();
    void valueToStore();
};

void EditCheck::insertsAtTheCaret_data()
{
    QTest::addColumn<QString>("before");
    QTest::addColumn<QString>("insert");
    QTest::addColumn<QString>("after");

    QTest::newRow("digit at the end") << u"12|"_s << u"3"_s << u"123|"_s;
    QTest::newRow("digit in the middle") << u"1|3"_s << u"2"_s << u"12|3"_s;
    QTest::newRow("replaces the selection") << u"1[23]4"_s << u"×"_s << u"1×|4"_s;
    QTest::newRow("function") << u"2×|"_s << u"sin("_s << u"2×sin(|"_s;
    QTest::newRow("integral selects its first Blank")
        << u"|"_s << u"integrate(▢; ▢; ▢)"_s << u"integrate([▢]; ▢; ▢)"_s;
    QTest::newRow("root after text selects its first Blank")
        << u"2+|"_s << u"root(▢; ▢)"_s << u"2+root([▢]; ▢)"_s;
    QTest::newRow("derivative") << u"|"_s << u"diff(▢; x)"_s << u"diff([▢]; x)"_s;
    QTest::newRow("sum in the middle")
        << u"2×|+1"_s << u"sum(▢; ▢; ▢)"_s << u"2×sum([▢]; ▢; ▢)+1"_s;
    QTest::newRow("template over a selection") << u"[5]"_s << u"comb(▢; ▢)"_s << u"comb([▢]; ▢)"_s;
    QTest::newRow("operator replaces the one before") << u"2+|"_s << u"×"_s << u"2×|"_s;
    QTest::newRow("same operator twice is one") << u"2+|"_s << u"+"_s << u"2+|"_s;
    QTest::newRow("operator replaces mod") << u"5 mod |"_s << u"+"_s << u"5+|"_s;
    QTest::newRow("mod replaces an operator") << u"5×|"_s << u" mod "_s << u"5 mod |"_s;
    QTest::newRow("minus after times is a sign") << u"2×|"_s << u"−"_s << u"2×−|"_s;
    QTest::newRow("minus after power is a sign") << u"2^|"_s << u"−"_s << u"2^−|"_s;
    QTest::newRow("minus replaces plus") << u"2+|"_s << u"−"_s << u"2−|"_s;
    QTest::newRow("minus after a sign does nothing") << u"2×−|"_s << u"−"_s << u"2×−|"_s;
    QTest::newRow("operator replaces an operator and its sign") << u"2×−|"_s << u"+"_s << u"2+|"_s;
    QTest::newRow("operator on an empty line does nothing") << u"|"_s << u"+"_s << u"|"_s;
    QTest::newRow("operator after a bracket does nothing") << u"(|"_s << u"×"_s << u"(|"_s;
    QTest::newRow("operator after a separator does nothing")
        << u"gcd(4; |"_s << u"÷"_s << u"gcd(4; |"_s;
    QTest::newRow("operator over a leading minus does nothing") << u"−|"_s << u"+"_s << u"−|"_s;
    QTest::newRow("minus starts a line") << u"|"_s << u"−"_s << u"−|"_s;
    QTest::newRow("operator in the middle looks before the caret")
        << u"2+|3"_s << u"×"_s << u"2×|3"_s;
    QTest::newRow("operator replaces a selection") << u"2[+]3"_s << u"×"_s << u"2×|3"_s;
}

void EditCheck::insertsAtTheCaret()
{
    QFETCH(QString, before);
    QFETCH(QString, insert);
    QFETCH(QString, after);
    QCOMPARE(drawnAfter(before, insertion(fieldDrawn(before), insert, false)), after);
}

void EditCheck::afterEquals_data()
{
    QTest::addColumn<QString>("insert");
    QTest::addColumn<QString>("after");

    QTest::newRow("plus continues from Ans") << u"+"_s << u"Ans+|"_s;
    QTest::newRow("minus continues from Ans") << u"−"_s << u"Ans−|"_s;
    QTest::newRow("times continues from Ans") << u"×"_s << u"Ans×|"_s;
    QTest::newRow("divide continues from Ans") << u"÷"_s << u"Ans÷|"_s;
    QTest::newRow("square continues from Ans") << u"^2"_s << u"Ans^2|"_s;
    QTest::newRow("reciprocal continues from Ans") << u"^(−1)"_s << u"Ans^(−1)|"_s;
    QTest::newRow("factorial continues from Ans") << u"!"_s << u"Ans!|"_s;
    QTest::newRow("percent continues from Ans") << u"%"_s << u"Ans%|"_s;
    QTest::newRow("mod continues from Ans") << u" mod "_s << u"Ans mod |"_s;
    QTest::newRow("power continues from Ans") << u"^"_s << u"Ans^|"_s;
    QTest::newRow("cube continues from Ans") << u"^3"_s << u"Ans^3|"_s;
    QTest::newRow("exponent bracket starts fresh") << u"e^("_s << u"e^(|"_s;
    QTest::newRow("ten to the starts fresh") << u"10^("_s << u"10^(|"_s;
    QTest::newRow("square root starts fresh") << u"√("_s << u"√(|"_s;
    QTest::newRow("root template starts fresh") << u"root(▢; ▢)"_s << u"root([▢]; ▢)"_s;
    QTest::newRow("memory starts fresh") << u"M"_s << u"M|"_s;
    QTest::newRow("digit starts fresh") << u"5"_s << u"5|"_s;
    QTest::newRow("point starts fresh") << u"."_s << u".|"_s;
    QTest::newRow("function starts fresh") << u"sin("_s << u"sin(|"_s;
    QTest::newRow("bracket starts fresh") << u"("_s << u"(|"_s;
    QTest::newRow("constant starts fresh") << u"π"_s << u"π|"_s;
    QTest::newRow("template starts fresh") << u"sum(▢; ▢; ▢)"_s << u"sum([▢]; ▢; ▢)"_s;
}

void EditCheck::afterEquals()
{
    QFETCH(QString, insert);
    QFETCH(QString, after);
    const QString committed = u"12×7+|3"_s;
    QCOMPARE(drawnAfter(committed, insertion(fieldDrawn(committed), insert, true)), after);
}

void EditCheck::backspace_data()
{
    QTest::addColumn<QString>("before");
    QTest::addColumn<QString>("after");

    QTest::newRow("one digit") << u"123|"_s << u"12|"_s;
    QTest::newRow("one operator") << u"12+|"_s << u"12|"_s;
    QTest::newRow("whole function name") << u"2+sin(|"_s << u"2+|"_s;
    QTest::newRow("whole inverse function name") << u"asin(|"_s << u"|"_s;
    QTest::newRow("whole function name before the caret") << u"sin(|30)"_s << u"|30)"_s;
    QTest::newRow("cube root") << u"cbrt(|"_s << u"|"_s;
    QTest::newRow("absolute value") << u"2×abs(|"_s << u"2×|"_s;
    QTest::newRow("hyperbolic") << u"sinh(|"_s << u"|"_s;
    QTest::newRow("after a digit") << u"3sin(|"_s << u"3|"_s;
    QTest::newRow("closing bracket is one character") << u"sin(30)|"_s << u"sin(30|"_s;
    QTest::newRow("matrix rank") << u"rk(|"_s << u"|"_s;
    QTest::newRow("mod with its spaces") << u"5 mod |"_s << u"5|"_s;
    QTest::newRow("a name without a bracket goes one letter at a time") << u"Ans|"_s << u"An|"_s;
    QTest::newRow("root sign keeps the sign") << u"√(|"_s << u"√|"_s;
    QTest::newRow("power bracket alone") << u"10^(|"_s << u"10^|"_s;
    QTest::newRow("selection only") << u"1[23]4"_s << u"1|4"_s;
    QTest::newRow("selected Blank") << u"integrate([▢]; ▢; ▢)"_s << u"integrate(|; ▢; ▢)"_s;
}

void EditCheck::backspace()
{
    QFETCH(QString, before);
    QFETCH(QString, after);
    const std::optional<TextChange> deletion = backspaceDeletion(fieldDrawn(before));
    QVERIFY(deletion.has_value());
    QCOMPARE(drawnAfter(before, *deletion), after);
}

void EditCheck::backspaceAtTheStartDoesNothing()
{
    QVERIFY(!backspaceDeletion(fieldDrawn(u"|12"_s)).has_value());
    QVERIFY(!backspaceDeletion(fieldDrawn(u"|"_s)).has_value());
}

void EditCheck::tabMovesBetweenBlanks_data()
{
    QTest::addColumn<QString>("before");
    QTest::addColumn<bool>("forward");
    QTest::addColumn<QString>("after");

    QTest::newRow("Tab to the second")
        << u"integrate([▢]; ▢; ▢)"_s << true << u"integrate(▢; [▢]; ▢)"_s;
    QTest::newRow("Tab to the third")
        << u"integrate(▢; [▢]; ▢)"_s << true << u"integrate(▢; ▢; [▢])"_s;
    QTest::newRow("Tab wraps to the first")
        << u"integrate(▢; ▢; [▢])"_s << true << u"integrate([▢]; ▢; ▢)"_s;
    QTest::newRow("Tab from the caret") << u"|2+root(▢; ▢)"_s << true << u"2+root([▢]; ▢)"_s;
    QTest::newRow("Tab after a filled Blank")
        << u"integrate(x|; ▢; ▢)"_s << true << u"integrate(x; [▢]; ▢)"_s;
    QTest::newRow("Tab from the caret before a Blank")
        << u"root(|▢; ▢)"_s << true << u"root([▢]; ▢)"_s;
    QTest::newRow("Tab from past the last wraps") << u"root(▢; ▢)|"_s << true << u"root([▢]; ▢)"_s;
    QTest::newRow("Tab on the only Blank stays") << u"sin([▢])"_s << true << u"sin([▢])"_s;
    QTest::newRow("Shift+Tab on the only Blank stays") << u"sin([▢])"_s << false << u"sin([▢])"_s;
    QTest::newRow("Shift+Tab to the previous")
        << u"integrate(▢; [▢]; ▢)"_s << false << u"integrate([▢]; ▢; ▢)"_s;
    QTest::newRow("Shift+Tab wraps to the last")
        << u"integrate([▢]; ▢; ▢)"_s << false << u"integrate(▢; ▢; [▢])"_s;
    QTest::newRow("Shift+Tab from the end")
        << u"integrate(▢; ▢; ▢)|"_s << false << u"integrate(▢; ▢; [▢])"_s;
    QTest::newRow("Shift+Tab from the start wraps")
        << u"|root(▢; ▢)"_s << false << u"root(▢; [▢])"_s;
}

void EditCheck::tabMovesBetweenBlanks()
{
    QFETCH(QString, before);
    QFETCH(bool, forward);
    QFETCH(QString, after);
    const std::optional<TextChange> selection = blankSelection(fieldDrawn(before), forward);
    QVERIFY(selection.has_value());
    QCOMPARE(selection->text, QString());
    QCOMPARE(selection->to, selection->from);
    QCOMPARE(drawnAfter(before, *selection), after);
}

void EditCheck::tabWithoutBlanksDoesNothing()
{
    QVERIFY(!blankSelection(fieldDrawn(u"12+3|"_s), true).has_value());
    QVERIFY(!blankSelection(fieldDrawn(u"|12+3"_s), false).has_value());
}

void EditCheck::flipsTheSignOfTheNumberBeforeTheCaret_data()
{
    QTest::addColumn<QString>("before");
    QTest::addColumn<QString>("after");

    QTest::newRow("whole number") << u"12|"_s << u"−12|"_s;
    QTest::newRow("back again") << u"−12|"_s << u"12|"_s;
    QTest::newRow("decimal") << u"2.5|"_s << u"−2.5|"_s;
    QTest::newRow("last number only") << u"3×45|"_s << u"3×−45|"_s;
    QTest::newRow("number inside a call") << u"sin(30|"_s << u"sin(−30|"_s;
    QTest::newRow("number before the caret, not after") << u"12|+3"_s << u"−12|+3"_s;
    QTest::newRow("taking away becomes adding") << u"2−3|"_s << u"2+3|"_s;
    QTest::newRow("adding becomes taking away") << u"2+3|"_s << u"2−3|"_s;
    QTest::newRow("after a closed bracket") << u"(1+2)−3|"_s << u"(1+2)+3|"_s;
    QTest::newRow("after a percent sign") << u"5%−3|"_s << u"5%+3|"_s;
    QTest::newRow("a sign inside a call") << u"root(−3|"_s << u"root(3|"_s;
    QTest::newRow("a sign after a separator") << u"root(8; −3|"_s << u"root(8; 3|"_s;
    QTest::newRow("a sign after mod") << u"7 mod −3|"_s << u"7 mod 3|"_s;
    QTest::newRow("the answer") << u"Ans|"_s << u"−Ans|"_s;
    QTest::newRow("the answer back again") << u"−Ans|"_s << u"Ans|"_s;
    QTest::newRow("the answer after an operator") << u"2−Ans|"_s << u"2+Ans|"_s;
    QTest::newRow("a minus after an operator is its sign") << u"2×−3|"_s << u"2×3|"_s;
    QTest::newRow("no number inserts a minus") << u"sin(|"_s << u"sin(−|"_s;
    QTest::newRow("empty line") << u"|"_s << u"−|"_s;
}

void EditCheck::flipsTheSignOfTheNumberBeforeTheCaret()
{
    QFETCH(QString, before);
    QFETCH(QString, after);
    QCOMPARE(drawnAfter(before, signFlip(fieldDrawn(before), false)), after);
}

void EditCheck::clearingEmptiesTheLine()
{
    QCOMPARE(drawnAfter(u"12+3|"_s, clearing(fieldDrawn(u"12+3|"_s))), u"|"_s);
    QCOMPARE(drawnAfter(u"1[2]"_s, clearing(fieldDrawn(u"1[2]"_s))), u"|"_s);
}

void EditCheck::pasteDropsGrouping_data()
{
    QTest::addColumn<QString>("clipboard");
    QTest::addColumn<QString>("pasted");

    QTest::newRow("commas") << u"1,234,567"_s << u"1234567"_s;
    QTest::newRow("spaces") << u"1 234 567"_s << u"1234567"_s;
    QTest::newRow("narrow no-break spaces") << u"12\u202F345"_s << u"12345"_s;
    QTest::newRow("thin spaces") << u"12\u2009345"_s << u"12345"_s;
    QTest::newRow("no-break spaces") << u"12\u00A0345"_s << u"12345"_s;
    QTest::newRow("Indian grouping") << u"12,34,567"_s << u"1234567"_s;
    QTest::newRow("negative grouped") << u"−1,234"_s << u"−1234"_s;
    QTest::newRow("two grouped numbers") << u"1,234 + 2,345"_s << u"1234 + 2345"_s;
    QTest::newRow("grouped decimals")
        << u"0.916\u202F666\u202F666\u202F667"_s << u"0.916666666667"_s;
    QTest::newRow("grouped with a decimal point") << u"1,234.5"_s << u"1234.5"_s;
    QTest::newRow("two digits after a comma are not a group") << u"1,23"_s << u"1,23"_s;
    QTest::newRow("four digits after a comma are not a group") << u"1,2345"_s << u"1,2345"_s;
    QTest::newRow("comma and space between arguments") << u"gcd(12, 345)"_s << u"gcd(12, 345)"_s;
    QTest::newRow("words keep their spaces") << u"5 ft to cm"_s << u"5 ft to cm"_s;
    QTest::newRow("line breaks") << u"12\r\n+3\n"_s << u"12+3"_s;
}

void EditCheck::pasteDropsGrouping()
{
    QFETCH(QString, clipboard);
    QFETCH(QString, pasted);
    QCOMPARE(pastable(clipboard), pasted);
}

void EditCheck::matrixFunctions_data()
{
    QTest::addColumn<QString>("before");
    QTest::addColumn<bool>("afterEquals");
    QTest::addColumn<bool>("answerIsMatrix");
    QTest::addColumn<QString>("after");

    QTest::newRow("after a matrix answer takes Ans")
        << u"[1 2;3 4]|"_s << true << true << u"det(Ans)|"_s;
    QTest::newRow("after a matrix answer with part of it selected")
        << u"transpose([B])"_s << true << true << u"det(Ans)|"_s;
    QTest::newRow("after a number answer starts fresh") << u"2+3|"_s << true << false << u"det(|"_s;
    QTest::newRow("wraps a selected Variable") << u"2×[A]"_s << false << false << u"2×det(A)|"_s;
    QTest::newRow("wraps a selected expression")
        << u"[B+C]×2"_s << false << false << u"det(B+C)|×2"_s;
    QTest::newRow("opens at the caret") << u"2×|"_s << false << false << u"2×det(|"_s;
    QTest::newRow("a matrix answer being edited is not Ans")
        << u"[1 2;3 4]+|"_s << false << true << u"[1 2;3 4]+det(|"_s;
}

void EditCheck::matrixFunctions()
{
    QFETCH(QString, before);
    QFETCH(bool, afterEquals);
    QFETCH(bool, answerIsMatrix);
    QFETCH(QString, after);
    const TextChange change =
        matrixFunctionApplied(fieldDrawn(before), u"det("_s, afterEquals, answerIsMatrix);
    QCOMPARE(drawnAfter(before, change), after);
}

void EditCheck::valueToStore_data()
{
    QTest::addColumn<QString>("field");
    QTest::addColumn<bool>("afterEquals");
    QTest::addColumn<QString>("stored");

    QTest::newRow("after equals stores Ans") << u"12×7+3|"_s << true << u"Ans"_s;
    QTest::newRow("an empty line stores Ans") << u"|"_s << false << u"Ans"_s;
    QTest::newRow("a line of spaces stores Ans") << u"  |"_s << false << u"Ans"_s;
    QTest::newRow("a typed line stores what it says") << u"5+3|"_s << false << u"5+3"_s;
    QTest::newRow("a selection stores only itself") << u"2×[7+3]"_s << false << u"7+3"_s;
    QTest::newRow("a selection after equals stores itself") << u"[12]×7"_s << true << u"12"_s;
}

void EditCheck::valueToStore()
{
    QFETCH(QString, field);
    QFETCH(bool, afterEquals);
    QFETCH(QString, stored);
    QCOMPARE(::valueToStore(fieldDrawn(field), afterEquals), stored);
}

std::unique_ptr<QObject> editCheck()
{
    return std::make_unique<EditCheck>();
}

#include "editcheck.moc"
