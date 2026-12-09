#include "pdfpageimage.h"

#include <QImage>
#include <QRunnable>
#include <atomic>
#include <poppler-document.h>
#include <poppler-image.h>
#include <poppler-page-renderer.h>
#include <poppler-page.h>

#include "pdfshelf.h"

using namespace Qt::StringLiterals;

namespace {

constexpr auto kProvider = "pdfpage"_L1;
constexpr int kPainterThreads = 2;
constexpr double kPointsPerInch = 72.0;
constexpr double kUnaskedScale = 2.0;
constexpr int kLongestSide = 8192;

struct PageAsked {
    QString path;
    int index = -1;
};

PageAsked pageAskedBy(const QString &id)
{
    const QStringList parts = id.split(u'/');
    if (parts.size() != 3)
        return {};
    const QByteArray path = QByteArray::fromBase64(
        parts[2].toLatin1(), QByteArray::Base64UrlEncoding | QByteArray::OmitTrailingEquals);
    bool numbered = false;
    const int index = parts[1].toInt(&numbered);
    return numbered ? PageAsked{QString::fromUtf8(path), index} : PageAsked{};
}

double scaleFitting(const QSizeF &page, const QSize &asked)
{
    double scale = kUnaskedScale;
    if (asked.width() > 0 && asked.height() > 0)
        scale = qMin(asked.width() / page.width(), asked.height() / page.height());
    else if (asked.width() > 0)
        scale = asked.width() / page.width();
    else if (asked.height() > 0)
        scale = asked.height() / page.height();
    return qMin(scale, kLongestSide / qMax(page.width(), page.height()));
}

QImage pictureOf(const poppler::image &painted)
{
    const QImage borrowed(reinterpret_cast<const uchar *>(painted.const_data()), painted.width(),
                          painted.height(), painted.bytes_per_row(), QImage::Format_ARGB32);
    return borrowed.copy();
}

QImage paintedPage(OpenPdf &pdf, int index, const QSize &asked)
{
    std::lock_guard using_(pdf.using_);
    std::unique_ptr<poppler::page> page(pdf.document->create_page(index));
    if (!page)
        return {};
    const poppler::rectf box = page->page_rect(poppler::crop_box);
    QSizeF size(box.width(), box.height());
    if (page->orientation() == poppler::page::landscape || page->orientation() == poppler::page::seascape)
        size.transpose();
    if (size.isEmpty())
        return {};
    const double dotsPerInch = scaleFitting(size, asked) * kPointsPerInch;
    poppler::page_renderer renderer;
    renderer.set_render_hints(poppler::page_renderer::antialiasing |
                              poppler::page_renderer::text_antialiasing |
                              poppler::page_renderer::text_hinting);
    renderer.set_image_format(poppler::image::format_argb32);
    return pictureOf(renderer.render_page(page.get(), dotsPerInch, dotsPerInch));
}

class PdfPageResponse : public QQuickImageResponse, public QRunnable
{
public:
    PdfPageResponse(const PageAsked &asked, const QSize &size) : m_asked(asked), m_size(size)
    {
        setAutoDelete(false);
    }

    void run() override
    {
        if (!m_cancelled)
            paint();
        Q_EMIT finished();
    }
    void cancel() override { m_cancelled = true; }
    QString errorString() const override { return m_error; }
    QQuickTextureFactory *textureFactory() const override
    {
        return QQuickTextureFactory::textureFactoryForImage(m_picture);
    }

private:
    void paint()
    {
        const std::shared_ptr<OpenPdf> pdf = PdfShelf::instance().opened(m_asked.path);
        m_picture = pdf && !pdf->document->is_locked() ? paintedPage(*pdf, m_asked.index, m_size) : QImage();
        if (m_picture.isNull())
            m_error = u"page %1 of %2 can't be drawn"_s.arg(m_asked.index + 1).arg(m_asked.path);
    }

    PageAsked m_asked;
    QSize m_size;
    QImage m_picture;
    QString m_error;
    std::atomic_bool m_cancelled = false;
};

}

PdfPageImageProvider::PdfPageImageProvider()
{
    m_painters.setMaxThreadCount(kPainterThreads);
}

QString PdfPageImageProvider::providerId()
{
    return QString(kProvider);
}

QUrl PdfPageImageProvider::sourceOf(const QString &path, int index, qint64 modified)
{
    const QByteArray encoded =
        path.toUtf8().toBase64(QByteArray::Base64UrlEncoding | QByteArray::OmitTrailingEquals);
    return QUrl(u"image://%1/%2/%3/%4"_s.arg(kProvider).arg(modified).arg(index).arg(QString::fromLatin1(encoded)));
}

QQuickImageResponse *PdfPageImageProvider::requestImageResponse(const QString &id,
                                                                const QSize &requestedSize)
{
    auto *response = new PdfPageResponse(pageAskedBy(id), requestedSize);
    m_painters.start(response);
    return response;
}
