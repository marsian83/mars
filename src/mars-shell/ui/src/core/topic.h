#pragma once

#include <QObject>
#include <QPointer>
#include <QQmlParserStatus>
#include <QVariant>
#include <QtQml/qqmlregistration.h>

#include "client.h"

class Topic : public QObject, public QQmlParserStatus
{
    Q_OBJECT
    QML_ELEMENT
    Q_INTERFACES(QQmlParserStatus)
    Q_PROPERTY(QString name READ name WRITE setName NOTIFY nameChanged)
    Q_PROPERTY(QVariantMap data READ data NOTIFY changed)
    Q_PROPERTY(QVariant value READ value NOTIFY changed)
    Q_PROPERTY(RowModel *rows READ rows NOTIFY nameChanged)
    Q_PROPERTY(QVariantList list READ list NOTIFY listChanged)
    Q_PROPERTY(bool ready READ ready NOTIFY changed)
public:
    explicit Topic(QObject *parent = nullptr) : QObject(parent) {}
    ~Topic() override;

    QString name() const { return m_name; }
    void setName(const QString &n);
    QVariantMap data() const;
    QVariant value() const;
    RowModel *rows() const;
    QVariantList list() const;
    bool ready() const;

    void classBegin() override {}
    void componentComplete() override;

Q_SIGNALS:
    void nameChanged();
    void listChanged();
    void changed();
    void event(const QString &name, const QVariant &data);

private:
    void attach();
    void detach();
    void markListStale() { m_listStale = true; }
    void announceList();

    QString m_name;
    QPointer<TopicData> m_data;
    bool m_complete = false;
    bool m_listStale = false;
};
