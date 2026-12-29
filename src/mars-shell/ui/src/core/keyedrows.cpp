#include "keyedrows.h"

void KeyedRows::setFrom(const QVariantList &from)
{
    if (from == m_from)
        return;
    m_from = from;
    QList<QVariantMap> wanted;
    wanted.reserve(from.size());
    for (const QVariant &row : from)
        wanted.append(row.toMap());
    m_rows->turnInto(wanted);
    Q_EMIT fromChanged();
}
