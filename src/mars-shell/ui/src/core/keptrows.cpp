#include "keptrows.h"

void KeptRows::setFrom(RowModel *from)
{
    if (from == m_from)
        return;
    if (m_from)
        disconnect(m_from, nullptr, this, nullptr);
    m_from = from;
    if (from)
        connect(from, &RowModel::settled, this, &KeptRows::follow);
    follow();
    Q_EMIT fromChanged();
}
