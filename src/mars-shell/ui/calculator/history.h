#pragma once

#include <QAbstractListModel>
#include <QDate>
#include <QList>
#include <QString>
#include <QThreadPool>
#include <QtQml/qqmlregistration.h>

#include "answer.h"
#include "historyline.h"

class History : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(int count READ rowCount NOTIFY countChanged FINAL)
    Q_PROPERTY(bool monthFirst READ monthFirst WRITE setMonthFirst NOTIFY monthFirstChanged FINAL)
public:
    static constexpr qsizetype kKeptLines = 1000;
    static constexpr qsizetype kRewriteAfterExtra = 200;

    enum Roles { ExpressionRole = Qt::UserRole + 1, ResultRole, ExactRole, DayRole, StartsDayRole };

    explicit History(QObject *parent = nullptr);
    explicit History(const QString &file, QObject *parent = nullptr);
    ~History() override;

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    bool monthFirst() const { return m_monthFirst; }
    void setMonthFirst(bool monthFirst);

    Q_INVOKABLE void record(const Answer &answer);
    Q_INVOKABLE void pick(int row, bool expression);
    Q_INVOKABLE void clear();
    Q_INVOKABLE void followToday();

Q_SIGNALS:
    void countChanged();
    void monthFirstChanged();
    void loaded();
    void recorded();
    void insertAsked(const QString &text);

private:
    void load();
    void receive(const QList<HistoryLine> &newestFirst, qsizetype linesOnDisk, quint64 generation);
    void keepWithinCap();
    void rewriteIfLong();
    void renameDays();
    QDate dayOf(int row) const;

    QString m_file;
    QList<HistoryLine> m_lines;
    QDate m_today;
    bool m_monthFirst = false;
    qsizetype m_linesOnDisk = 0;
    quint64 m_generation = 0;
    QThreadPool m_disk;
};
