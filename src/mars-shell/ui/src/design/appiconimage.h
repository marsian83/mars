#pragma once

#include <QQuickAsyncImageProvider>
#include <QThreadPool>

class AppIconImageProvider : public QQuickAsyncImageProvider
{
public:
    AppIconImageProvider();

    static QString providerId();
    QQuickImageResponse *requestImageResponse(const QString &id, const QSize &requested) override;

private:
    QThreadPool m_painters;
};
