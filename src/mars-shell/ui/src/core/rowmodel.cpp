#include "rowmodel.h"

#include <algorithm>

#include "patch.h"

using namespace Qt::StringLiterals;

namespace {

QString listIdOf(const QVariantMap &row)
{
    return row.value(u"list_id"_s, row.value(u"id"_s)).toString();
}

}

int RowModel::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_rows.size());
}

QVariant RowModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_rows.size())
        return {};
    const QVariantMap &row = m_rows.at(index.row());
    if (role == RowRole)
        return row;
    if (role == IdRole)
        return row.value(u"id"_s);
    return {};
}

QHash<int, QByteArray> RowModel::roleNames() const
{
    return {{RowRole, "row"}, {IdRole, "rowId"}};
}

QVariantMap RowModel::get(int i) const
{
    return i >= 0 && i < m_rows.size() ? m_rows.at(i) : QVariantMap();
}

int RowModel::indexOf(const QString &id) const
{
    if (m_indexOfId.isEmpty())
        indexIds();
    return m_indexOfId.value(id, -1);
}

void RowModel::indexIds() const
{
    m_indexOfId.reserve(m_rows.size());
    for (int i = int(m_rows.size()) - 1; i >= 0; --i)
        m_indexOfId.insert(m_rows.at(i).value(u"id"_s).toString(), i);
}

QVariantList RowModel::all() const
{
    QVariantList out;
    out.reserve(m_rows.size());
    for (const QVariantMap &row : m_rows)
        out.append(row);
    return out;
}

void RowModel::reset(const QVariantList &rows)
{
    replaceAll(rows);
    Q_EMIT settled();
}

void RowModel::replaceAll(const QVariantList &rows)
{
    const int before = int(m_rows.size());
    beginResetModel();
    m_indexOfId.clear();
    m_rows.clear();
    m_rows.reserve(rows.size());
    for (const QVariant &row : rows)
        m_rows.append(row.toMap());
    endResetModel();
    if (before != m_rows.size())
        Q_EMIT countChanged();
}

bool RowModel::apply(const QVariantList &ops)
{
    const bool allFit = std::all_of(ops.cbegin(), ops.cend(),
                                    [this](const QVariant &op) { return applyOne(op.toMap()); });
    Q_EMIT settled();
    return allFit;
}

bool RowModel::applyOne(const QVariantMap &op)
{
    const QString kind = op.value(u"op"_s).toString();
    if (kind == u"insert")
        return insert(op);
    if (kind == u"remove")
        return remove(op);
    if (kind == u"update")
        return update(op);
    if (kind == u"move")
        return move(op);
    if (kind == u"reset") {
        replaceAll(op.value(u"rows"_s).toList());
        return true;
    }
    return false;
}

bool RowModel::insert(const QVariantMap &op)
{
    const int at = op.value(u"at"_s).toInt();
    const QVariantList rows = op.value(u"rows"_s).toList();
    const bool atFits = at >= 0 && at <= m_rows.size();
    if (!atFits || rows.isEmpty())
        return atFits && rows.isEmpty();
    QList<QVariantMap> added;
    added.reserve(rows.size());
    for (const QVariant &row : rows)
        added.append(row.toMap());
    putRows(at, added);
    Q_EMIT countChanged();
    return true;
}

bool RowModel::remove(const QVariantMap &op)
{
    const int at = op.value(u"at"_s).toInt();
    const int count = op.value(u"n"_s, 1).toInt();
    if (at < 0 || count < 1 || at + count > m_rows.size())
        return false;
    takeRows(at, count);
    Q_EMIT countChanged();
    return true;
}

bool RowModel::update(const QVariantMap &op)
{
    const int at = op.value(u"at"_s).toInt();
    if (at < 0 || at >= m_rows.size() || listIdOf(m_rows.at(at)) != op.value(u"id"_s).toString())
        return false;
    QVariant row = m_rows.at(at);
    patch::merge(row, op.value(u"set"_s));
    rewriteRow(at, row.toMap());
    return true;
}

bool RowModel::move(const QVariantMap &op)
{
    const int from = op.value(u"from"_s).toInt();
    const int to = op.value(u"to"_s).toInt();
    const int count = int(m_rows.size());
    if (from < 0 || from >= count || to < 0 || to >= count)
        return false;
    if (from != to)
        shiftRow(from, to);
    return true;
}

void RowModel::turnInto(const RowModel *other)
{
    turnInto(other ? other->m_rows : QList<QVariantMap>());
}

void RowModel::turnInto(const QList<QVariantMap> &wanted)
{
    const int before = int(m_rows.size());
    takeRowsMissingFrom(wanted);
    orderAs(wanted);
    if (before != m_rows.size())
        Q_EMIT countChanged();
    Q_EMIT settled();
}

void RowModel::takeRowsMissingFrom(const QList<QVariantMap> &wanted)
{
    QHash<QString, int> wantedTimes;
    for (const QVariantMap &row : wanted)
        ++wantedTimes[listIdOf(row)];
    QList<bool> stays;
    stays.reserve(m_rows.size());
    for (const QVariantMap &row : std::as_const(m_rows))
        stays.append(wantedTimes[listIdOf(row)]-- > 0);
    for (int end = int(m_rows.size()); end > 0;) {
        int first = end;
        while (first > 0 && !stays.at(first - 1))
            --first;
        if (first < end)
            takeRows(first, end - first);
        end = first - 1;
    }
}

void RowModel::orderAs(const QList<QVariantMap> &wanted)
{
    QHash<QString, int> unplaced;
    for (const QVariantMap &row : std::as_const(m_rows))
        ++unplaced[listIdOf(row)];
    QHash<QString, int> wantedAt;
    for (int at = 0; at < wanted.size(); ++at)
        wantedAt.insert(listIdOf(wanted.at(at)), at);
    for (int at = 0; at < wanted.size(); ++at) {
        const QString id = listIdOf(wanted.at(at));
        if (unplaced.value(id) == 0) {
            int end = at + 1;
            while (end < wanted.size() && unplaced.value(listIdOf(wanted.at(end))) == 0)
                ++end;
            putRows(at, wanted.mid(at, end - at));
            at = end - 1;
            continue;
        }
        --unplaced[id];
        if (at + 1 < m_rows.size() && listIdOf(m_rows.at(at)) != id &&
            listIdOf(m_rows.at(at + 1)) == id) {
            const int home =
                std::min(wantedAt.value(listIdOf(m_rows.at(at))), int(m_rows.size()) - 1);
            if (home > at + 1)
                shiftRow(at, home);
        }
        int from = at;
        while (listIdOf(m_rows.at(from)) != id)
            ++from;
        if (from != at)
            shiftRow(from, at);
        if (m_rows.at(at) != wanted.at(at))
            rewriteRow(at, wanted.at(at));
    }
}

void RowModel::putRows(int at, const QList<QVariantMap> &rows)
{
    beginInsertRows({}, at, at + int(rows.size()) - 1);
    m_indexOfId.clear();
    m_rows.insert(at, rows.size(), QVariantMap());
    std::copy(rows.cbegin(), rows.cend(), m_rows.begin() + at);
    endInsertRows();
}

void RowModel::takeRows(int at, int count)
{
    beginRemoveRows({}, at, at + count - 1);
    m_indexOfId.clear();
    m_rows.remove(at, count);
    endRemoveRows();
}

void RowModel::shiftRow(int from, int to)
{
    beginMoveRows({}, from, from, {}, to > from ? to + 1 : to);
    m_indexOfId.clear();
    m_rows.move(from, to);
    endMoveRows();
}

void RowModel::rewriteRow(int at, const QVariantMap &row)
{
    if (row.value(u"id"_s) != m_rows.at(at).value(u"id"_s))
        m_indexOfId.clear();
    m_rows[at] = row;
    const QModelIndex changed = index(at);
    Q_EMIT dataChanged(changed, changed);
}
