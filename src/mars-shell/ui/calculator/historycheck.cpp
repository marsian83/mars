#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QLocale>
#include <QScopeGuard>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <chrono>
#include <ctime>

#include "history.h"
#include "windowcheck.h"

using namespace Qt::StringLiterals;
using namespace std::chrono_literals;

namespace {

constexpr std::chrono::milliseconds kLoadWait = 5s;
constexpr int kKept = int(History::kKeptLines);
constexpr qsizetype kLongerThanKept = History::kKeptLines + 50;
constexpr qsizetype kLongerThanRewrite = History::kKeptLines + History::kRewriteAfterExtra + 1;
constexpr QByteArrayView kHalfADayBehind = "WEST12";
constexpr QByteArrayView kHalfADayAhead = "EAST-12";
const QString kNarrowSpace = QString(QChar(0x202F));

HistoryLine numbered(qsizetype number)
{
    const QDateTime start(QDate(2026, 1, 1), QTime(8, 0));
    return {.time = start.addSecs(60 * number),
            .expression = QString::number(number) + u"+0"_s,
            .result = QString::number(number)};
}

HistoryLine at(const QDate &day, const QTime &time, const QString &expression)
{
    return {.time = QDateTime(day, time), .expression = expression, .result = u"1"_s};
}

Answer answered(const QString &expression, const QString &result, const QString &exact = {})
{
    return {.expression = expression, .result = result, .exact = exact};
}

qsizetype linesIn(const QString &file)
{
    QFile saved(file);
    if (!saved.open(QIODevice::ReadOnly))
        return -1;
    return saved.readAll().count('\n');
}

}

class HistoryCheck : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase();
    void cleanupTestCase();
    void survivesARestart();
    void leavesOutAnswersThatFailed();
    void groupsLinesByCalendarDay();
    void namesDaysByHowLongAgo();
    void keepsTheNewestLines();
    void shortensALongFile();
    void skipsATornLine();
    void keepsLinesRecordedWhileLoading();
    void insertsTheResultWithoutDigitGrouping();
    void insertsTheExpressionInBrackets();
    void clearedHistoryStaysClear();
    void daysAreNamedAnewWhenTheDateChanges();

private:
    QString fileNamed(const QString &name) const;
    static bool write(const QString &file, const QList<HistoryLine> &oldestFirst);
    static bool loaded(History &history);
    static QString shown(const History &history, int row, int role);
    static QString picked(const Answer &answer, bool expression, const QString &file);

    QTemporaryDir m_folder;
    QLocale m_locale;
};

void HistoryCheck::initTestCase()
{
    QVERIFY(m_folder.isValid());
    QLocale::setDefault(QLocale(QLocale::English, QLocale::UnitedKingdom));
}

void HistoryCheck::cleanupTestCase()
{
    QLocale::setDefault(m_locale);
}

QString HistoryCheck::fileNamed(const QString &name) const
{
    return m_folder.filePath(name + u"/history.jsonl"_s);
}

bool HistoryCheck::write(const QString &file, const QList<HistoryLine> &oldestFirst)
{
    QByteArray saved;
    for (const HistoryLine &line : oldestFirst)
        saved += savedLine(line);
    QDir().mkpath(QFileInfo(file).path());
    QFile out(file);
    return out.open(QIODevice::WriteOnly) && out.write(saved) == saved.size();
}

bool HistoryCheck::loaded(History &history)
{
    QSignalSpy loads(&history, &History::loaded);
    return loads.wait(kLoadWait);
}

QString HistoryCheck::shown(const History &history, int row, int role)
{
    return history.index(row).data(role).toString();
}

QString HistoryCheck::picked(const Answer &answer, bool expression, const QString &file)
{
    History history(file);
    if (!loaded(history))
        return u"not loaded"_s;
    history.record(answer);
    QSignalSpy inserts(&history, &History::insertAsked);
    history.pick(0, expression);
    return inserts.size() == 1 ? inserts.at(0).at(0).toString() : u"nothing asked"_s;
}

void HistoryCheck::survivesARestart()
{
    const QString file = fileNamed(u"restart"_s);
    {
        History history(file);
        QVERIFY(loaded(history));
        history.record(answered(u"1+1"_s, u"2"_s));
        history.record(answered(u"1÷3"_s, u"0.333 333 333 333"_s, u"1/3"_s));
    }
    History reopened(file);
    QVERIFY(loaded(reopened));
    QCOMPARE(reopened.rowCount(), 2);
    QCOMPARE(shown(reopened, 0, History::ExpressionRole), u"1÷3"_s);
    QCOMPARE(shown(reopened, 0, History::ResultRole), u"0.333 333 333 333"_s);
    QCOMPARE(shown(reopened, 0, History::ExactRole), u"1/3"_s);
    QCOMPARE(shown(reopened, 1, History::ExpressionRole), u"1+1"_s);
    QCOMPARE(shown(reopened, 1, History::ExactRole), QString());
}

void HistoryCheck::leavesOutAnswersThatFailed()
{
    const QString file = fileNamed(u"failed"_s);
    {
        History history(file);
        QVERIFY(loaded(history));
        history.record({.expression = u"1÷0"_s, .error = u"division by zero"_s});
        history.record({.expression = u"2^1000000000"_s, .error = u"stopped"_s});
        history.record({.expression = u"2+"_s});
        QCOMPARE(history.rowCount(), 0);
    }
    History reopened(file);
    QVERIFY(loaded(reopened));
    QCOMPARE(reopened.rowCount(), 0);
}

void HistoryCheck::groupsLinesByCalendarDay()
{
    const QDate today = QDate::currentDate();
    const QDate yesterday = today.addDays(-1);
    const QDate threeDaysAgo = today.addDays(-3);
    const QString file = fileNamed(u"days"_s);
    QVERIFY(
        write(file, {at(threeDaysAgo, QTime(12, 0), u"a"_s), at(yesterday, QTime(23, 59), u"b"_s),
                     at(today, QTime(0, 1), u"c"_s), at(today, QTime(0, 2), u"d"_s)}));
    History history(file);
    QVERIFY(loaded(history));
    QCOMPARE(history.rowCount(), 4);
    const QList<QString> expressions = {u"d"_s, u"c"_s, u"b"_s, u"a"_s};
    const QList<QString> days = {u"Today"_s, u"Today"_s, u"Yesterday"_s,
                                 QLocale().toString(threeDaysAgo, u"dddd"_s)};
    const QList<bool> startsDay = {true, false, true, true};
    for (int row = 0; row < history.rowCount(); ++row) {
        QCOMPARE(shown(history, row, History::ExpressionRole), expressions.at(row));
        QCOMPARE(shown(history, row, History::DayRole), days.at(row));
        QCOMPARE(history.index(row).data(History::StartsDayRole).toBool(), startsDay.at(row));
    }
    history.record(answered(u"e"_s, u"1"_s));
    QVERIFY(history.index(0).data(History::StartsDayRole).toBool());
    QVERIFY(!history.index(1).data(History::StartsDayRole).toBool());
}

void HistoryCheck::namesDaysByHowLongAgo()
{
    const QDate tuesday(2026, 12, 1);
    QCOMPARE(dayName(tuesday, tuesday, false), u"Today"_s);
    QCOMPARE(dayName(QDate(2026, 11, 30), tuesday, false), u"Yesterday"_s);
    QCOMPARE(dayName(QDate(2026, 11, 25), tuesday, false), u"Wednesday"_s);
    QCOMPARE(dayName(QDate(2026, 11, 24), tuesday, false), u"24 November"_s);
    QCOMPARE(dayName(QDate(2025, 12, 25), tuesday, false), u"25 December 2025"_s);
    QCOMPARE(dayName(QDate(2026, 12, 31), QDate(2027, 1, 1), false), u"Yesterday"_s);
    QCOMPARE(dayName(QDate(2026, 12, 29), QDate(2027, 1, 2), false), u"Tuesday"_s);
    QCOMPARE(dayName(QDate(2026, 12, 2), tuesday, false), u"2 December"_s);
    QCOMPARE(dayName(QDate(2026, 11, 24), tuesday, true), u"November 24"_s);
    QCOMPARE(dayName(QDate(2025, 12, 25), tuesday, true), u"December 25, 2025"_s);
}

void HistoryCheck::keepsTheNewestLines()
{
    const QString file = fileNamed(u"kept"_s);
    QList<HistoryLine> lines;
    for (qsizetype number = 0; number < kLongerThanKept; ++number)
        lines.append(numbered(number));
    QVERIFY(write(file, lines));
    History history(file);
    QVERIFY(loaded(history));
    const int last = kKept - 1;
    QCOMPARE(history.rowCount(), kKept);
    QCOMPARE(shown(history, 0, History::ResultRole), QString::number(kLongerThanKept - 1));
    QCOMPARE(shown(history, last, History::ResultRole),
             QString::number(kLongerThanKept - History::kKeptLines));
    history.record(answered(u"6×7"_s, u"42"_s));
    QCOMPARE(history.rowCount(), kKept);
    QCOMPARE(shown(history, 0, History::ResultRole), u"42"_s);
    QCOMPARE(shown(history, last, History::ResultRole),
             QString::number(kLongerThanKept - History::kKeptLines + 1));
}

void HistoryCheck::shortensALongFile()
{
    const QString file = fileNamed(u"long"_s);
    QList<HistoryLine> lines;
    for (qsizetype number = 0; number < kLongerThanRewrite; ++number)
        lines.append(numbered(number));
    QVERIFY(write(file, lines));
    {
        History history(file);
        QVERIFY(loaded(history));
        history.record(answered(u"6×7"_s, u"42"_s));
    }
    QCOMPARE(linesIn(file), History::kKeptLines + 1);
    History reopened(file);
    QVERIFY(loaded(reopened));
    QCOMPARE(reopened.rowCount(), kKept);
    QCOMPARE(shown(reopened, 0, History::ResultRole), u"42"_s);
    QCOMPARE(shown(reopened, 1, History::ResultRole), QString::number(kLongerThanRewrite - 1));
}

void HistoryCheck::skipsATornLine()
{
    const QString file = fileNamed(u"torn"_s);
    QByteArray saved = savedLine(numbered(1));
    saved += "{\"time\":5,\"expression\":\"2+\n";
    saved += "{\"time\":6,\"expression\":\"3+3\"}\n";
    saved += savedLine(numbered(2));
    QDir().mkpath(QFileInfo(file).path());
    QFile out(file);
    QVERIFY(out.open(QIODevice::WriteOnly));
    out.write(saved);
    out.close();
    History history(file);
    QVERIFY(loaded(history));
    QCOMPARE(history.rowCount(), 2);
    QCOMPARE(shown(history, 0, History::ResultRole), u"2"_s);
    QCOMPARE(shown(history, 1, History::ResultRole), u"1"_s);
}

void HistoryCheck::keepsLinesRecordedWhileLoading()
{
    const QString file = fileNamed(u"early"_s);
    QVERIFY(write(file, {numbered(1), numbered(2)}));
    {
        History history(file);
        history.record(answered(u"6×7"_s, u"42"_s));
        QVERIFY(loaded(history));
        QCOMPARE(history.rowCount(), 3);
        QCOMPARE(shown(history, 0, History::ResultRole), u"42"_s);
        QCOMPARE(shown(history, 1, History::ResultRole), u"2"_s);
        QCOMPARE(shown(history, 2, History::ResultRole), u"1"_s);
    }
    History reopened(file);
    QVERIFY(loaded(reopened));
    QCOMPARE(reopened.rowCount(), 3);
    QCOMPARE(shown(reopened, 0, History::ResultRole), u"42"_s);
}

void HistoryCheck::insertsTheResultWithoutDigitGrouping()
{
    const QString file = fileNamed(u"results"_s);
    const QString grouped = u"1"_s + kNarrowSpace + u"234"_s + kNarrowSpace + u"567"_s;
    QCOMPARE(picked(answered(u"1234567"_s, grouped), false, file), u"1234567"_s);
    QCOMPARE(picked(answered(u"5 ft to cm"_s, u"152.4\u202Fcm"_s), false, file), u"152.4 cm"_s);
    QCOMPARE(picked(answered(u"[1 2; 3 4]"_s, u"[1 2; 3 4]"_s), false, file), u"[1 2; 3 4]"_s);
    QCOMPARE(picked(answered(u"2−6"_s, u"−4"_s), false, file), u"(−4)"_s);
    QCOMPARE(picked(answered(u"11÷12"_s, u"0.916 666 666 667"_s, u"11/12"_s), false, file),
             u"(11/12)"_s);
}

void HistoryCheck::insertsTheExpressionInBrackets()
{
    const QString file = fileNamed(u"expressions"_s);
    QCOMPARE(picked(answered(u"2+3"_s, u"5"_s), true, file), u"(2+3)"_s);
    QCOMPARE(picked(answered(u"(1+2)"_s, u"3"_s), true, file), u"(1+2)"_s);
    QCOMPARE(picked(answered(u"(1+2)×(3+4)"_s, u"21"_s), true, file), u"((1+2)×(3+4))"_s);
    QCOMPARE(picked(answered(u"sin(30)"_s, u"0.5"_s), true, file), u"(sin(30))"_s);
}

void HistoryCheck::clearedHistoryStaysClear()
{
    const QString file = fileNamed(u"cleared"_s);
    QVERIFY(write(file, {numbered(1)}));
    {
        History history(file);
        QVERIFY(loaded(history));
        history.record(answered(u"6×7"_s, u"42"_s));
        history.clear();
        QCOMPARE(history.rowCount(), 0);
        history.record(answered(u"1+1"_s, u"2"_s));
    }
    History reopened(file);
    QVERIFY(loaded(reopened));
    QCOMPARE(reopened.rowCount(), 1);
    QCOMPARE(shown(reopened, 0, History::ResultRole), u"2"_s);
}

void HistoryCheck::daysAreNamedAnewWhenTheDateChanges()
{
    const bool zoneSet = qEnvironmentVariableIsSet("TZ");
    const QByteArray zone = qgetenv("TZ");
    const auto restored = qScopeGuard([zoneSet, zone] {
        if (zoneSet)
            qputenv("TZ", zone);
        else
            qunsetenv("TZ");
        tzset();
    });
    qputenv("TZ", kHalfADayBehind);
    tzset();
    History history(fileNamed(u"midnight"_s));
    QVERIFY(loaded(history));
    history.record(answered(u"6×7"_s, u"42"_s));
    QCOMPARE(shown(history, 0, History::DayRole), u"Today"_s);
    QSignalSpy changes(&history, &History::dataChanged);
    qputenv("TZ", kHalfADayAhead);
    tzset();
    history.followToday();
    QCOMPARE(changes.count(), 1);
    QCOMPARE(shown(history, 0, History::DayRole), u"Yesterday"_s);
}

std::unique_ptr<QObject> historyCheck()
{
    return std::make_unique<HistoryCheck>();
}

#include "historycheck.moc"
