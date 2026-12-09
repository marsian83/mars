#include "rowmodel.h"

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

bool RowModel::apply(const QVariantMap &op)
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
        reset(op.value(u"rows"_s).toList());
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
    beginInsertRows({}, at, at + int(rows.size()) - 1);
    m_indexOfId.clear();
    for (int i = 0; i < rows.size(); ++i)
        m_rows.insert(at + i, rows.at(i).toMap());
    endInsertRows();
    Q_EMIT countChanged();
    return true;
}

bool RowModel::remove(const QVariantMap &op)
{
    const int at = op.value(u"at"_s).toInt();
    const int count = op.value(u"n"_s, 1).toInt();
    if (at < 0 || count < 1 || at + count > m_rows.size())
        return false;
    beginRemoveRows({}, at, at + count - 1);
    m_indexOfId.clear();
    m_rows.remove(at, count);
    endRemoveRows();
    Q_EMIT countChanged();
    return true;
}

bool RowModel::update(const QVariantMap &op)
{
    const int at = op.value(u"at"_s).toInt();
    if (at < 0 || at >= m_rows.size()
        || listIdOf(m_rows.at(at)) != op.value(u"id"_s).toString())
        return false;
    QVariant row = m_rows.at(at);
    patch::merge(row, op.value(u"set"_s));
    const QVariantMap merged = row.toMap();
    if (merged.value(u"id"_s) != m_rows.at(at).value(u"id"_s))
        m_indexOfId.clear();
    m_rows[at] = merged;
    const QModelIndex changed = index(at);
    Q_EMIT dataChanged(changed, changed);
    return true;
}

bool RowModel::move(const QVariantMap &op)
{
    const int from = op.value(u"from"_s).toInt();
    const int to = op.value(u"to"_s).toInt();
    const int count = int(m_rows.size());
    if (from < 0 || from >= count || to < 0 || to >= count)
        return false;
    if (from == to)
        return true;
    beginMoveRows({}, from, from, {}, to > from ? to + 1 : to);
    m_indexOfId.clear();
    m_rows.move(from, to);
    endMoveRows();
    return true;
}
