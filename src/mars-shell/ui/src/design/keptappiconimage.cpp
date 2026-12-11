#include "keptappiconimage.h"

#include "appiconshelf.h"

using namespace Qt::StringLiterals;

QString KeptAppIconImageProvider::providerId()
{
    return u"keptappicon"_s;
}

QImage KeptAppIconImageProvider::requestImage(const QString &id, QSize *size, const QSize &)
{
    const QImage picture = AppIconShelf::instance().picture(AppIconAsked::fromId(id));
    if (size)
        *size = picture.size();
    return picture;
}
