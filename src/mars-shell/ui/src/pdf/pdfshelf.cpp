#include "pdfshelf.h"

#include <QFileInfo>
#include <poppler-document.h>
#include <poppler-page.h>

namespace {

constexpr qsizetype kKeptDocuments = 4;

bool turnedSideways(poppler::page::orientation_enum orientation)
{
    return orientation == poppler::page::landscape || orientation == poppler::page::seascape;
}

QSizeF shownSizeOf(const poppler::page &page)
{
    const poppler::rectf box = page.page_rect(poppler::crop_box);
    const QSizeF upright(box.width(), box.height());
    return turnedSideways(page.orientation()) ? upright.transposed() : upright;
}

std::shared_ptr<OpenPdf> load(const QString &path, const QDateTime &modified)
{
    std::unique_ptr<poppler::document> document(
        poppler::document::load_from_file(QFile::encodeName(path).toStdString()));
    if (!document)
        return nullptr;
    auto pdf = std::make_shared<OpenPdf>();
    pdf->document = std::move(document);
    pdf->modified = modified;
    return pdf;
}

}

PdfShelf &PdfShelf::instance()
{
    static PdfShelf shelf;
    return shelf;
}

std::shared_ptr<OpenPdf> PdfShelf::keptAsIs(const QString &path, const QDateTime &modified)
{
    std::lock_guard keeping(m_keeping);
    for (qsizetype at = 0; at < m_kept.size(); ++at) {
        if (m_kept[at].path != path || m_kept[at].pdf->modified != modified)
            continue;
        m_kept.move(at, 0);
        return m_kept.first().pdf;
    }
    return nullptr;
}

std::shared_ptr<OpenPdf> PdfShelf::opened(const QString &path)
{
    const QDateTime modified = QFileInfo(path).lastModified();
    if (std::shared_ptr<OpenPdf> kept = keptAsIs(path, modified))
        return kept;
    std::shared_ptr<OpenPdf> pdf = load(path, modified);
    if (!pdf)
        return nullptr;
    pdf->outline = outlineOf(*pdf->document);
    std::lock_guard keeping(m_keeping);
    m_kept.removeIf([&](const Kept &kept) { return kept.path == path; });
    m_kept.prepend({path, pdf});
    if (m_kept.size() > kKeptDocuments)
        m_kept.resize(kKeptDocuments);
    return pdf;
}

PdfOutline PdfShelf::outlineOf(poppler::document &document)
{
    PdfOutline outline;
    outline.locked = document.is_locked();
    if (outline.locked)
        return outline;
    const int count = document.pages();
    outline.pageSizes.reserve(count);
    for (int index = 0; index < count; ++index) {
        std::unique_ptr<poppler::page> page(document.create_page(index));
        outline.pageSizes.append(page ? shownSizeOf(*page) : QSizeF());
    }
    return outline;
}
