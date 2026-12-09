#pragma once

#include <QQuickAsyncImageProvider>
#include <QThreadPool>
#include <QUrl>

class PdfPageImageProvider : public QQuickAsyncImageProvider
{
public:
    PdfPageImageProvider();

    static QString providerId();
    static QUrl sourceOf(const QString &path, int index, qint64 modified);
    QQuickImageResponse *requestImageResponse(const QString &id, const QSize &requestedSize) override;

private:
    QThreadPool m_painters;
};
