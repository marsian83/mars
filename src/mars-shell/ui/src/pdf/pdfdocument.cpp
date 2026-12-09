#include "pdfdocument.h"

#include <QCoreApplication>
#include <QFileInfo>
#include <QPointer>
#include <QThreadPool>

#include "pdfpageimage.h"
#include "pdfshelf.h"

void PdfDocument::setPath(const QString &path)
{
    if (path == m_path)
        return;
    m_path = path;
    const int generation = ++m_generation;
    Q_EMIT pathChanged();
    const QDateTime modified = path.isEmpty() ? QDateTime() : QFileInfo(path).lastModified();
    if (const std::shared_ptr<OpenPdf> kept = path.isEmpty() ? nullptr : PdfShelf::instance().keptAsIs(path, modified)) {
        take(generation, true, kept->outline, modified.toMSecsSinceEpoch());
        return;
    }
    m_pageSizes.clear();
    m_status = path.isEmpty() ? Empty : Loading;
    Q_EMIT loaded();
    if (path.isEmpty())
        return;
    QThreadPool::globalInstance()->start([document = QPointer(this), generation, path] {
        const qint64 modified = QFileInfo(path).lastModified().toMSecsSinceEpoch();
        const std::shared_ptr<OpenPdf> pdf = PdfShelf::instance().opened(path);
        const PdfOutline outline = pdf ? pdf->outline : PdfOutline();
        QMetaObject::invokeMethod(qApp, [document, generation, opened = bool(pdf), outline, modified] {
            if (document)
                document->take(generation, opened, outline, modified);
        });
    });
}

void PdfDocument::take(int generation, bool opened, const PdfOutline &outline, qint64 modified)
{
    if (generation != m_generation)
        return;
    m_pageSizes = outline.pageSizes;
    m_modified = modified;
    m_status = !opened ? Failed : outline.locked ? Locked : Ready;
    Q_EMIT loaded();
}

QVariantList PdfDocument::pageSizes() const
{
    QVariantList sizes;
    sizes.reserve(m_pageSizes.size());
    for (const QSizeF &size : m_pageSizes)
        sizes.append(size);
    return sizes;
}

QSizeF PdfDocument::widestPage() const
{
    QSizeF widest;
    for (const QSizeF &size : m_pageSizes) {
        if (size.width() > widest.width())
            widest = size;
    }
    return widest;
}

QUrl PdfDocument::pageSource(int index) const
{
    if (m_status != Ready || index < 0 || index >= count())
        return {};
    return PdfPageImageProvider::sourceOf(m_path, index, m_modified);
}
