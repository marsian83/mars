#pragma once

#include <QDateTime>
#include <QSizeF>
#include <QString>
#include <QVector>
#include <memory>
#include <mutex>

namespace poppler {
class document;
}

struct PdfOutline {
    bool locked = false;
    QVector<QSizeF> pageSizes;
};

struct OpenPdf {
    std::mutex using_;
    std::unique_ptr<poppler::document> document;
    QDateTime modified;
    PdfOutline outline;
};

class PdfShelf
{
public:
    static PdfShelf &instance();

    std::shared_ptr<OpenPdf> opened(const QString &path);
    std::shared_ptr<OpenPdf> keptAsIs(const QString &path, const QDateTime &modified);

private:
    static PdfOutline outlineOf(poppler::document &document);

    struct Kept {
        QString path;
        std::shared_ptr<OpenPdf> pdf;
    };

    std::mutex m_keeping;
    QVector<Kept> m_kept;
};
