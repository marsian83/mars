#include "edits.h"

#include <QRegularExpression>

using namespace Qt::StringLiterals;

namespace {

const QRegularExpression kContinuesAnswer(u"^([+−×÷^!%]| mod )"_s);
const QRegularExpression kBinaryOperator(u"^([+−×÷^]| mod )$"_s);
const QRegularExpression kOperatorTail(u"(?:[+−×÷^]| mod )−?$"_s);
const QRegularExpression kOperandMissing(u"(^|[(;]\\s*)$"_s);
const QRegularExpression kFunctionNameTail(u"([A-Za-z]+\\(|\\s?mod\\s?)$"_s);
const QRegularExpression kNumberTail(u"([+−]?)(\\d[\\d.]*|%1)$"_s.arg(kAnswerName));
const QRegularExpression kOperandTail(u"[^+−×÷^(;,=\\[\\s]\\s*(?<! mod )$"_s);
const QRegularExpression kLineBreaks(u"[\\r\\n]+"_s);
const QRegularExpression
    kDigitGrouping(u"(\\d)[\\s\\x{2009}\\x{202F}\\x{00A0},]"
                   u"(?=(?:\\d{2}[\\s\\x{2009}\\x{202F}\\x{00A0},])*\\d{3}(?!\\d))"_s);

TextChange replacement(int from, int to, const QString &text)
{
    const int blank = int(text.indexOf(kBlank));
    if (blank >= 0)
        return {.from = from,
                .to = to,
                .text = text,
                .selectionStart = from + blank,
                .selectionEnd = from + blank + 1};
    const int caret = from + int(text.size());
    return {.from = from, .to = to, .text = text, .selectionStart = caret, .selectionEnd = caret};
}

TextChange selectionOf(int from, int to)
{
    return {.from = from, .to = from, .selectionStart = from, .selectionEnd = to};
}

TextChange operatorPlaced(const TextField &field, const QString &op)
{
    const int caret = field.selectionStart;
    const QString before = field.text.first(caret);
    const QRegularExpressionMatch tail = kOperatorTail.match(before);
    const int from = tail.hasMatch() ? int(tail.capturedStart()) : caret;
    const QString previous = tail.captured();
    if (op == kMinus) {
        if (previous.endsWith(kMinus))
            return replacement(caret, caret, {});
        if (previous == u"+")
            return replacement(from, caret, op);
        return replacement(caret, caret, op);
    }
    if (kOperandMissing.match(before.first(from)).hasMatch())
        return replacement(caret, caret, {});
    return replacement(from, caret, op);
}

}

TextChange insertion(const TextField &field, const QString &insert, bool afterEquals)
{
    if (!afterEquals) {
        if (field.selectionStart == field.selectionEnd && kBinaryOperator.match(insert).hasMatch())
            return operatorPlaced(field, insert);
        return replacement(field.selectionStart, field.selectionEnd, insert);
    }
    const QString start = kContinuesAnswer.match(insert).hasMatch() ? kAnswerName : QString();
    return replacement(0, int(field.text.size()), start + insert);
}

TextChange matrixFunctionApplied(const TextField &field, const QString &opening, bool afterEquals,
                                 bool answerIsMatrix)
{
    if (afterEquals && answerIsMatrix)
        return replacement(0, int(field.text.size()), opening + kAnswerName + u')');
    if (afterEquals || field.selectionStart == field.selectionEnd)
        return insertion(field, opening, afterEquals);
    const QString selected =
        field.text.sliced(field.selectionStart, field.selectionEnd - field.selectionStart);
    return replacement(field.selectionStart, field.selectionEnd, opening + selected + u')');
}

std::optional<TextChange> backspaceDeletion(const TextField &field)
{
    if (field.selectionStart != field.selectionEnd)
        return replacement(field.selectionStart, field.selectionEnd, {});
    if (field.selectionStart == 0)
        return std::nullopt;
    const QRegularExpressionMatch name =
        kFunctionNameTail.match(field.text.first(field.selectionStart));
    const int deleted = name.hasMatch() ? int(name.capturedLength()) : 1;
    return replacement(field.selectionStart - deleted, field.selectionStart, {});
}

std::optional<TextChange> blankSelection(const TextField &field, bool forward)
{
    const QString &text = field.text;
    qsizetype next = -1;
    if (forward)
        next = text.indexOf(kBlank, field.selectionEnd);
    else if (field.selectionStart > 0)
        next = text.lastIndexOf(kBlank, field.selectionStart - 1);
    if (next < 0)
        next = forward ? text.indexOf(kBlank) : text.lastIndexOf(kBlank, -1);
    if (next < 0)
        return std::nullopt;
    return selectionOf(int(next), int(next) + 1);
}

TextChange signFlip(const TextField &field, bool afterEquals)
{
    if (afterEquals)
        return rewriting(field, kMinus + kAnswerName);
    const int caret = field.selectionEnd;
    const QRegularExpressionMatch number = kNumberTail.match(field.text.first(caret));
    if (!number.hasMatch())
        return insertion(field, kMinus, false);
    const QString sign = number.captured(1);
    const QString operand = number.captured(2);
    const int from = int(number.capturedStart());
    const bool joinsTwo = !sign.isEmpty() && kOperandTail.match(field.text.first(from)).hasMatch();
    const QString positive = joinsTwo ? u"+"_s : QString();
    const QString turned = sign == kMinus ? positive : QString(kMinus);
    return replacement(from, caret, turned + operand);
}

TextChange clearing(const TextField &field)
{
    return rewriting(field, {});
}

TextChange rewriting(const TextField &field, const QString &text)
{
    return replacement(0, int(field.text.size()), text);
}

TextChange caretMove(int position)
{
    return selectionOf(position, position);
}

QString pastable(const QString &clipboard)
{
    QString text = clipboard;
    text.remove(kLineBreaks);
    text.replace(kDigitGrouping, u"\\1"_s);
    return text;
}

QString valueToStore(const TextField &field, bool afterEquals)
{
    if (field.selectionStart != field.selectionEnd)
        return field.text.sliced(field.selectionStart, field.selectionEnd - field.selectionStart);
    if (afterEquals || field.text.trimmed().isEmpty())
        return kAnswerName;
    return field.text;
}
