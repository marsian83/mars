#pragma once

#include <QObject>
#include <QSizeF>
#include <QUrl>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

struct PdfOutline;

class PdfDocument : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QString path READ path WRITE setPath NOTIFY pathChanged)
    Q_PROPERTY(Status status READ status NOTIFY loaded)
    Q_PROPERTY(int count READ count NOTIFY loaded)
    Q_PROPERTY(QVariantList pageSizes READ pageSizes NOTIFY loaded)
    Q_PROPERTY(QSizeF widestPage READ widestPage NOTIFY loaded)
public:
    enum Status { Empty, Loading, Ready, Failed, Locked };
    Q_ENUM(Status)

    explicit PdfDocument(QObject *parent = nullptr) : QObject(parent) {}

    QString path() const { return m_path; }
    void setPath(const QString &path);
    Status status() const { return m_status; }
    int count() const { return int(m_pageSizes.size()); }
    QVariantList pageSizes() const;
    QSizeF widestPage() const;

    Q_INVOKABLE QUrl pageSource(int index) const;

Q_SIGNALS:
    void pathChanged();
    void loaded();

private:
    void take(int generation, bool opened, const PdfOutline &outline, qint64 modified);

    QString m_path;
    Status m_status = Empty;
    QVector<QSizeF> m_pageSizes;
    qint64 m_modified = 0;
    int m_generation = 0;
};
