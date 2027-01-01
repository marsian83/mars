#pragma once

#include <QString>

struct ShownAnswer
{
    QString lead;
    QString other;
    QString full;
    QString clipboardText;

    friend bool operator==(const ShownAnswer &, const ShownAnswer &) = default;
};

QString withoutGrouping(const QString &value);
ShownAnswer shownAnswer(const QString &result, const QString &exact, bool exactLeads);
