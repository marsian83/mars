#pragma once

#include <QAbstractListModel>
#include <QHash>
#include <QVariant>
#include <QtQml/qqmlregistration.h>

class RowModel : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("a Topic's rows")
    Q_PROPERTY(int count READ count NOTIFY countChanged)
public:
    enum Roles { RowRole = Qt::UserRole + 1, IdRole };
    explicit RowModel(QObject *parent = nullptr) : QAbstractListModel(parent) {}

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    int count() const { return int(m_rows.size()); }
    Q_INVOKABLE QVariantMap get(int i) const;
    Q_INVOKABLE int indexOf(const QString &id) const;
    Q_INVOKABLE QVariantList all() const;

    void reset(const QVariantList &rows);
    bool apply(const QVariantList &ops);
    void turnInto(const RowModel *other);
    void turnInto(const QList<QVariantMap> &wanted);

Q_SIGNALS:
    void countChanged();
    void settled();

private:
    bool applyOne(const QVariantMap &op);
    void replaceAll(const QVariantList &rows);
    bool insert(const QVariantMap &op);
    bool remove(const QVariantMap &op);
    bool update(const QVariantMap &op);
    bool move(const QVariantMap &op);
    void putRows(int at, const QList<QVariantMap> &rows);
    void takeRows(int at, int count);
    void shiftRow(int from, int to);
    void rewriteRow(int at, const QVariantMap &row);
    void takeRowsMissingFrom(const QList<QVariantMap> &wanted);
    void orderAs(const QList<QVariantMap> &wanted);
    void indexIds() const;

    QList<QVariantMap> m_rows;
    mutable QHash<QString, int> m_indexOfId;
};
