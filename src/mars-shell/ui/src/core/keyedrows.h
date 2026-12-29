#pragma once

#include <QObject>
#include <QVariant>
#include <QtQml/qqmlregistration.h>

#include "rowmodel.h"

class KeyedRows : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QVariantList from READ from WRITE setFrom NOTIFY fromChanged)
    Q_PROPERTY(RowModel *rows READ rows CONSTANT)
public:
    explicit KeyedRows(QObject *parent = nullptr) : QObject(parent), m_rows(new RowModel(this)) {}

    QVariantList from() const { return m_from; }
    void setFrom(const QVariantList &from);
    RowModel *rows() const { return m_rows; }

Q_SIGNALS:
    void fromChanged();

private:
    QVariantList m_from;
    RowModel *m_rows;
};
