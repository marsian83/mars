#include "appiconimage.h"

#include "appiconshelf.h"

#include <QRunnable>

#include <atomic>

using namespace Qt::StringLiterals;

namespace {

constexpr int kPainterThreads = 2;

class AppIconResponse : public QQuickImageResponse, public QRunnable
{
public:
    explicit AppIconResponse(const AppIconAsked &asked) : m_asked(asked) { setAutoDelete(false); }

    void run() override
    {
        if (!m_cancelled)
            m_picture = AppIconShelf::instance().picture(m_asked);
        Q_EMIT finished();
    }
    void cancel() override { m_cancelled = true; }
    QString errorString() const override
    {
        return m_picture.isNull() ? u"%1 can't be drawn as an icon"_s.arg(m_asked.file) : QString();
    }
    QQuickTextureFactory *textureFactory() const override
    {
        return QQuickTextureFactory::textureFactoryForImage(m_picture);
    }

private:
    AppIconAsked m_asked;
    QImage m_picture;
    std::atomic_bool m_cancelled = false;
};

}

AppIconImageProvider::AppIconImageProvider()
{
    m_painters.setMaxThreadCount(kPainterThreads);
}

QString AppIconImageProvider::providerId()
{
    return u"appicon"_s;
}

QQuickImageResponse *AppIconImageProvider::requestImageResponse(const QString &id, const QSize &)
{
    auto *response = new AppIconResponse(AppIconAsked::fromId(id));
    m_painters.start(response);
    return response;
}
