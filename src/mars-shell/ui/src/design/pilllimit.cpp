#include "pilllimit.h"

#include <QCoreApplication>
#include <QJSEngine>
#include <algorithm>

#include "core/client.h"

PillLimit *PillLimit::instance()
{
    static PillLimit *limit = new PillLimit(QCoreApplication::instance());
    return limit;
}

PillLimit *PillLimit::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(instance(), QJSEngine::CppOwnership);
    return instance();
}

PillLimit::PillLimit(QObject *parent) : QObject(parent)
{
    m_topic = CoreClient::instance()->acquire(QStringLiteral("corners"));
    connect(m_topic, &TopicData::changed, this, &PillLimit::reload);
    reload();
}

void PillLimit::reload()
{
    if (!m_topic || !m_topic->ready)
        return;
    const qreal share = m_topic->state.value(QStringLiteral("pillLimit"), kNoLimit).toReal();
    const qreal growth = m_topic->state.value(QStringLiteral("controlShare"), 1).toReal();
    if (share == m_share && growth == m_growth)
        return;
    m_share = share;
    m_growth = growth;
    Q_EMIT changed();
}

qreal PillLimit::held(qreal corner, qreal atDefault, qreal side) const
{
    if (!active())
        return corner;
    return std::min(corner, std::max(side * m_share, atDefault));
}

qreal PillLimit::atDefault(qreal minimum) const
{
    return m_growth > 0 ? minimum / m_growth : minimum;
}
