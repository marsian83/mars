#include "topic.h"

#include "client.h"

#include <utility>

Topic::~Topic()
{
    detach();
}

void Topic::setName(const QString &n)
{
    if (n == m_name)
        return;
    detach();
    m_name = n;
    if (m_complete)
        attach();
    Q_EMIT nameChanged();
    Q_EMIT listChanged();
    Q_EMIT changed();
}

void Topic::componentComplete()
{
    m_complete = true;
    attach();
    Q_EMIT nameChanged();
    Q_EMIT listChanged();
    Q_EMIT changed();
}

void Topic::attach()
{
    if (m_name.isEmpty() || m_data)
        return;
    m_data = CoreClient::instance()->acquire(m_name);
    connect(m_data, &TopicData::changed, this, &Topic::changed);
    connect(m_data, &TopicData::event, this, &Topic::event);
    connect(m_data->rows, &RowModel::countChanged, this, &Topic::markListStale);
    connect(m_data->rows, &RowModel::dataChanged, this, &Topic::markListStale);
    connect(m_data->rows, &RowModel::modelReset, this, &Topic::markListStale);
    connect(m_data->rows, &RowModel::rowsMoved, this, &Topic::markListStale);
    connect(m_data->rows, &RowModel::settled, this, &Topic::announceList);
    connect(CoreClient::instance(), &CoreClient::staleChanged, this, &Topic::changed,
            Qt::UniqueConnection);
}

void Topic::detach()
{
    if (!m_data)
        return;
    disconnect(m_data, nullptr, this, nullptr);
    disconnect(m_data->rows, nullptr, this, nullptr);
    CoreClient::instance()->release(m_data);
    m_data = nullptr;
    m_listStale = false;
}

void Topic::announceList()
{
    if (std::exchange(m_listStale, false))
        Q_EMIT listChanged();
}

QVariantMap Topic::data() const
{
    return m_data ? m_data->state : QVariantMap();
}

QVariant Topic::value() const
{
    return m_data ? m_data->value : QVariant();
}

RowModel *Topic::rows() const
{
    return m_data ? m_data->rows : nullptr;
}

QVariantList Topic::list() const
{
    return m_data ? m_data->rows->all() : QVariantList();
}

bool Topic::ready() const
{
    return m_data && m_data->ready && !CoreClient::instance()->stale();
}
