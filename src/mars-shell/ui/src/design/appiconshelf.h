#pragma once

#include <QCache>
#include <QImage>
#include <QMutex>
#include <QString>

#include "appiconjudge.h"

struct AppIconAsked {
    QString look;
    QString file;
    qint64 modified = 0;
    int side = 0;
    bool small = false;

    QString id() const;
    static AppIconAsked fromId(const QString &id);
};

class AppIconShelf
{
public:
    static AppIconShelf &instance();

    bool holds(const QString &id);
    QImage picture(const AppIconAsked &asked);

private:
    struct Judged {
        appicon::Verdict verdict;
        QColor ground;
    };

    AppIconShelf();
    QImage drawn(const AppIconAsked &asked);
    Judged judged(const AppIconAsked &asked, const QImage &icon);

    QMutex m_lock;
    QCache<QString, QImage> m_pictures;
    QCache<QString, Judged> m_judged;
};
