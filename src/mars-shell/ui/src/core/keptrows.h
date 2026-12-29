#pragma once

#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

#include "rowmodel.h"

class KeptRows : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(RowModel *from READ from WRITE setFrom NOTIFY fromChanged)
    Q_PROPERTY(RowModel *rows READ rows CONSTANT)
public:
    explicit KeptRows(QObject *parent = nullptr) : QObject(parent), m_rows(new RowModel(this)) {}

    RowModel *from() const { return m_from; }
    void setFrom(RowModel *from);
    RowModel *rows() const { return m_rows; }

Q_SIGNALS:
    void fromChanged();

private:
    void follow() { m_rows->turnInto(m_from); }

    QPointer<RowModel> m_from;
    RowModel *m_rows;
};
