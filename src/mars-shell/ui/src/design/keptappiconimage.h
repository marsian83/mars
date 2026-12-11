#pragma once

#include <QQuickImageProvider>

class KeptAppIconImageProvider : public QQuickImageProvider
{
public:
    KeptAppIconImageProvider() : QQuickImageProvider(QQuickImageProvider::Image) {}

    static QString providerId();
    QImage requestImage(const QString &id, QSize *size, const QSize &requested) override;
};
