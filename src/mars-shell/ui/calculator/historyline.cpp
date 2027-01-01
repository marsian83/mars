#include "historyline.h"

#include <QJsonDocument>
#include <QJsonObject>
#include <QLocale>

#include "edits.h"
#include "shownanswer.h"

using namespace Qt::StringLiterals;

namespace {

const QString kTime = u"time"_s;
const QString kExpression = u"expression"_s;
const QString kResult = u"result"_s;
const QString kExact = u"exact"_s;
constexpr int kWeekDays = 7;

bool enclosedWhole(const QString &expression)
{
    if (!expression.startsWith(u'(') || !expression.endsWith(u')'))
        return false;
    int depth = 0;
    for (qsizetype at = 0; at < expression.size(); ++at) {
        if (expression.at(at) == u'(')
            ++depth;
        else if (expression.at(at) == u')')
            --depth;
        if (depth == 0)
            return at == expression.size() - 1;
    }
    return false;
}

}

QByteArray savedLine(const HistoryLine &line)
{
    QJsonObject saved{{kTime, line.time.toMSecsSinceEpoch()},
                      {kExpression, line.expression},
                      {kResult, line.result}};
    if (!line.exact.isEmpty())
        saved.insert(kExact, line.exact);
    return QJsonDocument(saved).toJson(QJsonDocument::Compact) + '\n';
}

std::optional<HistoryLine> readLine(QByteArrayView saved)
{
    const QJsonObject read = QJsonDocument::fromJson(saved.toByteArray()).object();
    const HistoryLine line{.time = QDateTime::fromMSecsSinceEpoch(read.value(kTime).toInteger()),
                           .expression = read.value(kExpression).toString(),
                           .result = read.value(kResult).toString(),
                           .exact = read.value(kExact).toString()};
    if (!read.value(kTime).isDouble() || line.expression.isEmpty() || line.result.isEmpty())
        return std::nullopt;
    return line;
}

QString resultInsertion(const HistoryLine &line)
{
    if (!line.exact.isEmpty())
        return u'(' + line.exact + u')';
    const QString result = withoutGrouping(line.result);
    if (result.startsWith(kMinus))
        return u'(' + result + u')';
    return result;
}

QString expressionInsertion(const HistoryLine &line)
{
    if (enclosedWhole(line.expression))
        return line.expression;
    return u'(' + line.expression + u')';
}

QString dayName(const QDate &day, const QDate &today, bool monthFirst)
{
    const qint64 daysAgo = day.daysTo(today);
    if (daysAgo == 0)
        return u"Today"_s;
    if (daysAgo == 1)
        return u"Yesterday"_s;
    const QLocale locale;
    if (daysAgo > 1 && daysAgo < kWeekDays)
        return locale.toString(day, u"dddd"_s);
    if (day.year() == today.year())
        return locale.toString(day, monthFirst ? u"MMMM d"_s : u"d MMMM"_s);
    return locale.toString(day, monthFirst ? u"MMMM d, yyyy"_s : u"d MMMM yyyy"_s);
}
