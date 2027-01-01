#include <QSignalSpy>
#include <QTest>

#include "entry.h"
#include "fielddrawing.h"
#include "windowcheck.h"

using namespace Qt::StringLiterals;

namespace {

const QString kTyped = u"12×7+3"_s;

Key inserting(const QString &insert)
{
    return {.insert = insert};
}

Key acting(KeyCommand command)
{
    return {.command = command};
}

Key applying(const QString &opening)
{
    return {.command = KeyCommand::MatrixFunction, .insert = opening};
}

const Answer kMatrixAnswer = {.expression = u"[1 2;3 4]"_s,
                              .result = u"[1  2; 3  4]"_s,
                              .rows = 2,
                              .columns = 2,
                              .cells = {u"1"_s, u"2"_s, u"3"_s, u"4"_s}};

}

class EntryCheck : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void init();
    void cleanup();
    void editingAsksForALiveAnswer();
    void liveAnswerShowsOnlyForTheTextOnScreen();
    void enterCommitsAndTheAnswerLands();
    void enterOnAnEmptyLineDoesNothing();
    void answerForAnotherExpressionIsIgnored();
    void secondEnterAfterLandingIsIgnored();
    void refusalPutsTheCaretAtTheSpot();
    void refusalWithoutASpotLeavesTheCaret();
    void editingClearsTheError();
    void operatorAfterEqualsContinuesFromAns();
    void digitAfterEqualsStartsFresh();
    void padKeysAfterEquals();
    void everyTypedOperatorContinuesFromAns_data();
    void everyTypedOperatorContinuesFromAns();
    void typedBracketAfterEqualsStartsFresh();
    void whileTypingAWrongExpressionShowsNothing();
    void refusalAtAMiddlePosition();
    void escAfterEqualsClearsTheLine();
    void tabWrapsThroughTheBlanks();
    void pasteAfterEqualsFollowsTheSameRule();
    void pasteReplacesTheSelection();
    void commitAfterTheAnswerWasReplacedAsksAgain();
    void controlCharacterAfterEqualsIsLeftToTheField();
    void symbolsAreTypedAsTheirSigns();
    void otherKeysAreLeftToTheField();
    void escCancelsAndClears();
    void acKeyIsEsc();
    void escDuringACommitDropsItsAnswer();
    void tabSelectsTheBlanks();
    void plusMinusKey();
    void backspaceKey();
    void pasteDropsGrouping();
    void openReplacesTheWholeLine();
    void openAfterEqualsStartsFromTheExpression();
    void refreshAsksAgainForWhatIsShown();
    void newFormatOfAnsUpdatesTheCommittedResult();
    void renewedRatesReplaceTheCommittedAnswer();
    void aRenewalForAnEditedLineIsIgnored();
    void swappedLeadReturnsOnEdit();
    void keysOutsideTheLineChangeNothing();
    void memoryKeysAskWithWhatIsShown();
    void memoryKeysOnAnEmptyLineDoNothing();
    void storeAndMatrixKeysAsk();
    void matrixAnswerShowsAsAGrid();
    void liveMatrixShowsOnlyForTheTextOnScreen();
    void matrixKeyAfterAMatrixAnswerTakesAns();
    void matrixKeyAfterANumberStartsFresh();
    void refusedStoreShowsLikeAnError();

private:
    void show(const QString &drawnField);
    void apply(const TextChange &change);
    QString shown() const;
    void commitAnswered(const QString &result, const QString &exact);

    std::unique_ptr<Entry> m_entry;
};

void EntryCheck::init()
{
    m_entry = std::make_unique<Entry>();
    connect(m_entry.get(), &Entry::changeAsked, m_entry.get(),
            [this](const TextChange &change) { apply(change); });
}

void EntryCheck::cleanup()
{
    m_entry.reset();
}

void EntryCheck::show(const QString &drawnField)
{
    const TextField field = fieldDrawn(drawnField);
    m_entry->setText(field.text);
    m_entry->setSelectionStart(field.selectionStart);
    m_entry->setSelectionEnd(field.selectionEnd);
}

void EntryCheck::apply(const TextChange &change)
{
    QString text = m_entry->text();
    if (change.to > change.from) {
        text.remove(change.from, change.to - change.from);
        m_entry->setText(text);
    }
    if (!change.text.isEmpty()) {
        text.insert(change.from, change.text);
        m_entry->setText(text);
    }
    m_entry->setSelectionStart(change.selectionStart);
    m_entry->setSelectionEnd(change.selectionEnd);
}

QString EntryCheck::shown() const
{
    return drawn({.text = m_entry->text(),
                  .selectionStart = m_entry->selectionStart(),
                  .selectionEnd = m_entry->selectionEnd()});
}

void EntryCheck::commitAnswered(const QString &result, const QString &exact)
{
    const QString expression = m_entry->text();
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    m_entry->answered({.expression = expression, .result = result, .exact = exact});
}

void EntryCheck::editingAsksForALiveAnswer()
{
    QSignalSpy evaluations(m_entry.get(), &Entry::evaluateAsked);
    show(kTyped + u"|"_s);
    QCOMPARE(evaluations.size(), 1);
    QCOMPARE(evaluations.first().first().toString(), kTyped);
}

void EntryCheck::liveAnswerShowsOnlyForTheTextOnScreen()
{
    show(kTyped + u"|"_s);
    m_entry->setLive({.expression = kTyped, .result = u"87"_s});
    QCOMPARE(m_entry->lead(), u"87"_s);
    QVERIFY(!m_entry->committed());
    m_entry->setLive({.expression = u"12×7"_s, .result = u"84"_s});
    QCOMPARE(m_entry->lead(), QString());
    m_entry->setLive({.expression = kTyped, .result = u"87"_s});
    show(kTyped + u"0|"_s);
    QCOMPARE(m_entry->lead(), QString());
}

void EntryCheck::enterCommitsAndTheAnswerLands()
{
    show(kTyped + u"|"_s);
    QSignalSpy commits(m_entry.get(), &Entry::commitAsked);
    QSignalSpy landed(m_entry.get(), &Entry::landed);
    QVERIFY(m_entry->typed(Qt::Key_Return, u"\r"_s));
    QCOMPARE(commits.size(), 1);
    QCOMPARE(commits.first().first().toString(), kTyped);
    QVERIFY(!m_entry->committed());
    m_entry->answered({.expression = kTyped, .result = u"87"_s});
    QVERIFY(m_entry->committed());
    QCOMPARE(m_entry->lead(), u"87"_s);
    QCOMPARE(landed.size(), 1);
    QCOMPARE(shown(), kTyped + u"|"_s);
}

void EntryCheck::enterOnAnEmptyLineDoesNothing()
{
    QSignalSpy commits(m_entry.get(), &Entry::commitAsked);
    QVERIFY(m_entry->typed(Qt::Key_Enter, u"\r"_s));
    show(u"  |"_s);
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    QCOMPARE(commits.size(), 0);
}

void EntryCheck::answerForAnotherExpressionIsIgnored()
{
    show(u"1+1|"_s);
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    QSignalSpy landed(m_entry.get(), &Entry::landed);
    m_entry->answered({.expression = u"2+2"_s, .result = u"4"_s});
    QVERIFY(!m_entry->committed());
    QCOMPARE(landed.size(), 0);
}

void EntryCheck::secondEnterAfterLandingIsIgnored()
{
    show(kTyped + u"|"_s);
    QSignalSpy commits(m_entry.get(), &Entry::commitAsked);
    commitAnswered(u"87"_s, {});
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    QCOMPARE(commits.size(), 1);
}

void EntryCheck::refusalPutsTheCaretAtTheSpot()
{
    show(u"(1+2|"_s);
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    QSignalSpy refused(m_entry.get(), &Entry::refused);
    m_entry->answered(
        {.expression = u"(1+2"_s, .error = u"missing closing bracket"_s, .errorPosition = 0});
    QCOMPARE(m_entry->error(), u"missing closing bracket"_s);
    QCOMPARE(shown(), u"|(1+2"_s);
    QCOMPARE(refused.size(), 1);
    QVERIFY(!m_entry->committed());
    QCOMPARE(m_entry->lead(), QString());
}

void EntryCheck::refusalWithoutASpotLeavesTheCaret()
{
    show(u"1/0|"_s);
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    m_entry->answered(
        {.expression = u"1/0"_s, .error = u"division by zero"_s, .errorPosition = -1});
    QCOMPARE(m_entry->error(), u"division by zero"_s);
    QCOMPARE(shown(), u"1/0|"_s);
}

void EntryCheck::editingClearsTheError()
{
    show(u"trace|"_s);
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    m_entry->answered({.expression = u"trace"_s, .error = u"unknown: trace"_s});
    show(u"trac|"_s);
    QCOMPARE(m_entry->error(), QString());
}

void EntryCheck::operatorAfterEqualsContinuesFromAns()
{
    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    QSignalSpy evaluations(m_entry.get(), &Entry::evaluateAsked);
    QVERIFY(m_entry->typed(Qt::Key_Plus, u"+"_s));
    QCOMPARE(shown(), u"Ans+|"_s);
    QVERIFY(!m_entry->committed());
    QCOMPARE(evaluations.last().first().toString(), u"Ans+"_s);

    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    QVERIFY(m_entry->typed(Qt::Key_Asterisk, u"*"_s));
    QCOMPARE(shown(), u"Ans×|"_s);
}

void EntryCheck::digitAfterEqualsStartsFresh()
{
    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    QVERIFY(m_entry->typed(Qt::Key_5, u"5"_s));
    QCOMPARE(shown(), u"5|"_s);
    QVERIFY(!m_entry->committed());

    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    QVERIFY(m_entry->typed(Qt::Key_S, u"s"_s));
    QCOMPARE(shown(), u"s|"_s);
}

void EntryCheck::padKeysAfterEquals()
{
    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    m_entry->press(inserting(u"÷"_s));
    QCOMPARE(shown(), u"Ans÷|"_s);

    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    m_entry->press(inserting(u"7"_s));
    QCOMPARE(shown(), u"7|"_s);

    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    m_entry->press(inserting(u"integrate(▢; ▢; ▢)"_s));
    QCOMPARE(shown(), u"integrate([▢]; ▢; ▢)"_s);
}

void EntryCheck::everyTypedOperatorContinuesFromAns_data()
{
    QTest::addColumn<int>("qtKey");
    QTest::addColumn<QString>("text");
    QTest::addColumn<QString>("after");

    QTest::newRow("minus") << int(Qt::Key_Minus) << u"-"_s << u"Ans−|"_s;
    QTest::newRow("slash") << int(Qt::Key_Slash) << u"/"_s << u"Ans÷|"_s;
    QTest::newRow("caret") << int(Qt::Key_AsciiCircum) << u"^"_s << u"Ans^|"_s;
    QTest::newRow("bang") << int(Qt::Key_Exclam) << u"!"_s << u"Ans!|"_s;
    QTest::newRow("percent") << int(Qt::Key_Percent) << u"%"_s << u"Ans%|"_s;
}

void EntryCheck::everyTypedOperatorContinuesFromAns()
{
    QFETCH(int, qtKey);
    QFETCH(QString, text);
    QFETCH(QString, after);
    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    QVERIFY(m_entry->typed(qtKey, text));
    QCOMPARE(shown(), after);
    QVERIFY(!m_entry->committed());
}

void EntryCheck::typedBracketAfterEqualsStartsFresh()
{
    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    QVERIFY(m_entry->typed(Qt::Key_ParenLeft, u"("_s));
    QCOMPARE(shown(), u"(|"_s);
}

void EntryCheck::whileTypingAWrongExpressionShowsNothing()
{
    show(u"(1+2|"_s);
    m_entry->setLive(
        {.expression = u"(1+2"_s, .error = u"missing closing bracket"_s, .errorPosition = 0});
    QCOMPARE(m_entry->error(), QString());
    QCOMPARE(m_entry->lead(), QString());
    QCOMPARE(shown(), u"(1+2|"_s);
}

void EntryCheck::refusalAtAMiddlePosition()
{
    show(u"2+*3|"_s);
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    m_entry->answered(
        {.expression = u"2+*3"_s, .error = u"misplaced operator"_s, .errorPosition = 2});
    QCOMPARE(shown(), u"2+|*3"_s);
}

void EntryCheck::escAfterEqualsClearsTheLine()
{
    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    QVERIFY(m_entry->typed(Qt::Key_Escape, u"\x1b"_s));
    QCOMPARE(shown(), u"|"_s);
    QVERIFY(!m_entry->committed());
    QCOMPARE(m_entry->lead(), QString());
}

void EntryCheck::tabWrapsThroughTheBlanks()
{
    show(u"|"_s);
    m_entry->insert(u"integrate(▢; ▢; ▢)"_s);
    QVERIFY(m_entry->typed(Qt::Key_Tab, u"\t"_s));
    QVERIFY(m_entry->typed(Qt::Key_Tab, u"\t"_s));
    QCOMPARE(shown(), u"integrate(▢; ▢; [▢])"_s);
    QVERIFY(m_entry->typed(Qt::Key_Tab, u"\t"_s));
    QCOMPARE(shown(), u"integrate([▢]; ▢; ▢)"_s);
    QVERIFY(m_entry->typed(Qt::Key_Backtab, QString()));
    QCOMPARE(shown(), u"integrate(▢; ▢; [▢])"_s);
}

void EntryCheck::pasteAfterEqualsFollowsTheSameRule()
{
    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    m_entry->paste(u"5"_s);
    QCOMPARE(shown(), u"5|"_s);
}

void EntryCheck::pasteReplacesTheSelection()
{
    show(u"1[23]4"_s);
    m_entry->paste(u"9\u202F876"_s);
    QCOMPARE(shown(), u"19876|4"_s);
}

void EntryCheck::commitAfterTheAnswerWasReplacedAsksAgain()
{
    show(kTyped + u"|"_s);
    QSignalSpy commits(m_entry.get(), &Entry::commitAsked);
    commitAnswered(u"87"_s, {});
    m_entry->insert(u"0"_s);
    QVERIFY(!m_entry->committed());
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    QCOMPARE(commits.size(), 2);
    QCOMPARE(commits.last().first().toString(), u"0"_s);
}

void EntryCheck::controlCharacterAfterEqualsIsLeftToTheField()
{
    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    QVERIFY(!m_entry->typed(Qt::Key_Delete, u"\x7f"_s));
    QVERIFY(!m_entry->typed(Qt::Key_Left, QString()));
    QCOMPARE(shown(), kTyped + u"|"_s);
    QVERIFY(m_entry->committed());
}

void EntryCheck::symbolsAreTypedAsTheirSigns()
{
    show(u"6|"_s);
    QVERIFY(m_entry->typed(Qt::Key_Asterisk, u"*"_s));
    QCOMPARE(shown(), u"6×|"_s);
    show(u"6×2|"_s);
    QVERIFY(m_entry->typed(Qt::Key_Slash, u"/"_s));
    QCOMPARE(shown(), u"6×2÷|"_s);
    show(u"6×2÷3|"_s);
    QVERIFY(m_entry->typed(Qt::Key_Minus, u"-"_s));
    QCOMPARE(shown(), u"6×2÷3−|"_s);
    QVERIFY(m_entry->typed(Qt::Key_Plus, u"+"_s));
    QCOMPARE(shown(), u"6×2÷3+|"_s);
}

void EntryCheck::otherKeysAreLeftToTheField()
{
    show(u"12|"_s);
    QSignalSpy changes(m_entry.get(), &Entry::changeAsked);
    QVERIFY(!m_entry->typed(Qt::Key_5, u"5"_s));
    QVERIFY(!m_entry->typed(Qt::Key_Backspace, u"\b"_s));
    QVERIFY(!m_entry->typed(Qt::Key_Left, QString()));
    QCOMPARE(changes.size(), 0);
}

void EntryCheck::escCancelsAndClears()
{
    show(u"12×7|"_s);
    QSignalSpy cancels(m_entry.get(), &Entry::cancelAsked);
    QSignalSpy changes(m_entry.get(), &Entry::changeAsked);
    QVERIFY(m_entry->typed(Qt::Key_Escape, u"\x1b"_s));
    QCOMPARE(cancels.size(), 1);
    QCOMPARE(shown(), u"|"_s);
    QVERIFY(m_entry->typed(Qt::Key_Escape, u"\x1b"_s));
    QCOMPARE(cancels.size(), 2);
    QCOMPARE(changes.size(), 1);
}

void EntryCheck::acKeyIsEsc()
{
    show(u"12×7|"_s);
    QSignalSpy cancels(m_entry.get(), &Entry::cancelAsked);
    m_entry->press(acting(KeyCommand::Clear));
    QCOMPARE(cancels.size(), 1);
    QCOMPARE(shown(), u"|"_s);
}

void EntryCheck::escDuringACommitDropsItsAnswer()
{
    const QString slow = u"sum(sqrt(x); 1; 10^9)"_s;
    show(slow + u"|"_s);
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    m_entry->typed(Qt::Key_Escape, u"\x1b"_s);
    QSignalSpy refused(m_entry.get(), &Entry::refused);
    m_entry->answered({.expression = slow, .error = u"stopped"_s});
    QCOMPARE(refused.size(), 0);
    QCOMPARE(m_entry->error(), QString());
}

void EntryCheck::tabSelectsTheBlanks()
{
    show(u"|"_s);
    m_entry->insert(u"integrate(▢; ▢; ▢)"_s);
    QCOMPARE(shown(), u"integrate([▢]; ▢; ▢)"_s);
    QVERIFY(m_entry->typed(Qt::Key_Tab, u"\t"_s));
    QCOMPARE(shown(), u"integrate(▢; [▢]; ▢)"_s);
    QVERIFY(m_entry->typed(Qt::Key_Backtab, QString()));
    QCOMPARE(shown(), u"integrate([▢]; ▢; ▢)"_s);
    show(u"12|"_s);
    QVERIFY(m_entry->typed(Qt::Key_Tab, u"\t"_s));
    QCOMPARE(shown(), u"12|"_s);
}

void EntryCheck::plusMinusKey()
{
    show(u"3×12|"_s);
    m_entry->press(acting(KeyCommand::Negate));
    QCOMPARE(shown(), u"3×−12|"_s);
    m_entry->press(acting(KeyCommand::Negate));
    QCOMPARE(shown(), u"3×12|"_s);

    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    m_entry->press(acting(KeyCommand::Negate));
    QCOMPARE(shown(), u"−Ans|"_s);
    m_entry->press(acting(KeyCommand::Negate));
    QCOMPARE(shown(), u"Ans|"_s);
}

void EntryCheck::backspaceKey()
{
    show(u"2+sin(|"_s);
    m_entry->press(acting(KeyCommand::Backspace));
    QCOMPARE(shown(), u"2+|"_s);
    m_entry->backspace();
    QCOMPARE(shown(), u"2|"_s);
}

void EntryCheck::openReplacesTheWholeLine()
{
    show(u"1[2]3"_s);
    m_entry->open(u"12*7+3"_s);
    QCOMPARE(shown(), u"12*7+3|"_s);
}

void EntryCheck::openAfterEqualsStartsFromTheExpression()
{
    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    m_entry->open(u"+5"_s);
    QCOMPARE(shown(), u"+5|"_s);
    QVERIFY(!m_entry->committed());
}

void EntryCheck::pasteDropsGrouping()
{
    show(u"2×|"_s);
    m_entry->paste(u"1,234,567"_s);
    QCOMPARE(shown(), u"2×1234567|"_s);

    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    m_entry->paste(u"+5"_s);
    QCOMPARE(shown(), u"Ans+5|"_s);
}

void EntryCheck::refreshAsksAgainForWhatIsShown()
{
    show(kTyped + u"|"_s);
    QSignalSpy evaluations(m_entry.get(), &Entry::evaluateAsked);
    m_entry->refresh();
    QCOMPARE(evaluations.last().first().toString(), kTyped);
    commitAnswered(u"87"_s, {});
    m_entry->refresh();
    QCOMPARE(evaluations.last().first().toString(), u"Ans"_s);
}

void EntryCheck::newFormatOfAnsUpdatesTheCommittedResult()
{
    show(kTyped + u"|"_s);
    m_entry->setLive({.expression = u"Ans"_s, .result = u"9"_s});
    QCOMPARE(m_entry->lead(), QString());
    commitAnswered(u"87"_s, {});
    m_entry->setLive({.expression = u"Ans"_s, .result = u"8.7E1"_s});
    QCOMPARE(m_entry->lead(), u"8.7E1"_s);
    QVERIFY(m_entry->committed());
    m_entry->setLive({.expression = u"12"_s, .result = u"12"_s});
    QCOMPARE(m_entry->lead(), u"8.7E1"_s);
}

void EntryCheck::renewedRatesReplaceTheCommittedAnswer()
{
    const QString conversion = u"100 EUR to USD"_s;
    show(conversion + u"|"_s);
    QSignalSpy landed(m_entry.get(), &Entry::landed);
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    m_entry->answered(
        {.expression = conversion, .result = u"$117.00"_s, .ratesDate = QDate(2026, 9, 28)});
    m_entry->renewed(
        {.expression = conversion, .result = u"$200.00"_s, .ratesDate = QDate::currentDate()});
    QVERIFY(m_entry->committed());
    QCOMPARE(m_entry->lead(), u"$200.00"_s);
    QCOMPARE(m_entry->ratesNote(), u"Rates from today"_s);
    QCOMPARE(landed.size(), 1);
}

void EntryCheck::aRenewalForAnEditedLineIsIgnored()
{
    const QString conversion = u"100 EUR to USD"_s;
    show(conversion + u"|"_s);
    commitAnswered(u"$117.00"_s, {});
    m_entry->press(inserting(u"7"_s));
    m_entry->renewed({.expression = conversion, .result = u"$200.00"_s});
    QVERIFY(!m_entry->committed());
    QCOMPARE(m_entry->lead(), QString());
}

void EntryCheck::swappedLeadReturnsOnEdit()
{
    show(u"11/12|"_s);
    commitAnswered(u"0.916\u202F666\u202F666\u202F667"_s, u"11/12"_s);
    QCOMPARE(m_entry->lead(), u"11/12"_s);
    QCOMPARE(m_entry->other(), u"0.916\u202F666\u202F666\u202F667 ≈"_s);
    m_entry->setExactLeads(false);
    QCOMPARE(m_entry->lead(), u"0.916\u202F666\u202F666\u202F667"_s);
    QCOMPARE(m_entry->clipboardText(), u"0.916666666667"_s);
    show(u"11/13|"_s);
    QVERIFY(m_entry->exactLeads());
}

void EntryCheck::keysOutsideTheLineChangeNothing()
{
    show(u"12|"_s);
    QSignalSpy changes(m_entry.get(), &Entry::changeAsked);
    QSignalSpy commits(m_entry.get(), &Entry::commitAsked);
    QSignalSpy cancels(m_entry.get(), &Entry::cancelAsked);
    for (const KeyCommand command : {KeyCommand::Shift, KeyCommand::Matrix, KeyCommand::Store,
                                     KeyCommand::MemoryAdd, KeyCommand::MemorySubtract})
        m_entry->press(acting(command));
    QCOMPARE(changes.size() + commits.size() + cancels.size(), 0);
}

void EntryCheck::memoryKeysAskWithWhatIsShown()
{
    QSignalSpy asks(m_entry.get(), &Entry::memoryChangeAsked);
    show(u"5+3|"_s);
    m_entry->press(acting(KeyCommand::MemoryAdd));
    show(u"2×[7+3]"_s);
    m_entry->press(acting(KeyCommand::MemorySubtract));
    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    m_entry->press(acting(KeyCommand::MemoryAdd));
    QCOMPARE(asks.size(), 3);
    QCOMPARE(asks.at(0), (QList<QVariant>{u"5+3"_s, true}));
    QCOMPARE(asks.at(1), (QList<QVariant>{u"7+3"_s, false}));
    QCOMPARE(asks.at(2), (QList<QVariant>{u"Ans"_s, true}));
    QCOMPARE(shown(), kTyped + u"|"_s);
}

void EntryCheck::memoryKeysOnAnEmptyLineDoNothing()
{
    QSignalSpy asks(m_entry.get(), &Entry::memoryChangeAsked);
    show(u" |"_s);
    m_entry->press(acting(KeyCommand::MemoryAdd));
    m_entry->press(acting(KeyCommand::MemorySubtract));
    QVERIFY(asks.isEmpty());
}

void EntryCheck::storeAndMatrixKeysAsk()
{
    QSignalSpy stores(m_entry.get(), &Entry::storeAsked);
    QSignalSpy matrices(m_entry.get(), &Entry::matrixAsked);
    show(u"12|"_s);
    m_entry->press(acting(KeyCommand::Store));
    QCOMPARE(stores.size(), 1);
    QCOMPARE(matrices.size(), 0);
    m_entry->press(acting(KeyCommand::Matrix));
    QCOMPARE(stores.size(), 1);
    QCOMPARE(matrices.size(), 1);
    QCOMPARE(m_entry->valueToStore(), u"12"_s);
}

void EntryCheck::matrixAnswerShowsAsAGrid()
{
    show(kMatrixAnswer.expression + u"|"_s);
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    QSignalSpy grids(m_entry.get(), &Entry::gridChanged);
    m_entry->answered(kMatrixAnswer);
    QCOMPARE(m_entry->grid().rows, 2);
    QCOMPARE(m_entry->grid().columns, 2);
    QCOMPARE(m_entry->grid().cells, kMatrixAnswer.cells);
    QCOMPARE(grids.size(), 1);
    m_entry->setLive({.expression = u"Ans"_s,
                      .result = u"[1  2; 3  4]"_s,
                      .rows = 2,
                      .columns = 2,
                      .cells = kMatrixAnswer.cells});
    QCOMPARE(grids.size(), 1);
    m_entry->press(inserting(u"5"_s));
    QVERIFY(!m_entry->grid().shown());
    QCOMPARE(grids.size(), 2);
}

void EntryCheck::liveMatrixShowsOnlyForTheTextOnScreen()
{
    show(kMatrixAnswer.expression + u"|"_s);
    m_entry->setLive(kMatrixAnswer);
    QVERIFY(m_entry->grid().shown());
    show(u"[1 2;3 4]+|"_s);
    QVERIFY(!m_entry->grid().shown());
}

void EntryCheck::matrixKeyAfterAMatrixAnswerTakesAns()
{
    show(kMatrixAnswer.expression + u"|"_s);
    m_entry->typed(Qt::Key_Return, u"\r"_s);
    m_entry->answered(kMatrixAnswer);
    m_entry->press(applying(u"inverse("_s));
    QCOMPARE(shown(), u"inverse(Ans)|"_s);
}

void EntryCheck::matrixKeyAfterANumberStartsFresh()
{
    show(kTyped + u"|"_s);
    commitAnswered(u"87"_s, {});
    m_entry->press(applying(u"det("_s));
    QCOMPARE(shown(), u"det(|"_s);
}

void EntryCheck::refusedStoreShowsLikeAnError()
{
    QSignalSpy refusals(m_entry.get(), &Entry::refused);
    show(u"5|"_s);
    m_entry->showRefusal(u"“kg” is already taken"_s);
    QCOMPARE(m_entry->error(), u"“kg” is already taken"_s);
    QCOMPARE(refusals.size(), 1);
    m_entry->press(inserting(u"1"_s));
    QCOMPARE(m_entry->error(), QString());
}

std::unique_ptr<QObject> entryCheck()
{
    return std::make_unique<EntryCheck>();
}

#include "entrycheck.moc"
