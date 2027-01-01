#include "shownanswer.h"

#include <QRegularExpression>

using namespace Qt::StringLiterals;

namespace {

const QRegularExpression
    kGroupingSpace(u"(?<=\\d)(?:[\\x{2009}\\x{202F}\\x{00A0}]| (?![^\\[]*\\]))(?=\\d)"_s);
const QRegularExpression kPrintedSpace(u"[\\x{2009}\\x{202F}\\x{00A0}]"_s);

}

QString withoutGrouping(const QString &value)
{
    QString ungrouped = value;
    return ungrouped.remove(kGroupingSpace).replace(kPrintedSpace, u" "_s);
}

ShownAnswer shownAnswer(const QString &result, const QString &exact, bool exactLeads)
{
    if (exact.isEmpty() || exact == result)
        return {.lead = result, .full = result, .clipboardText = withoutGrouping(result)};
    const QString &lead = exactLeads ? exact : result;
    const QString &other = exactLeads ? result : exact;
    return {.lead = lead,
            .other = other + u" ≈"_s,
            .full = exact + u" ≈ "_s + result,
            .clipboardText = withoutGrouping(lead)};
}
