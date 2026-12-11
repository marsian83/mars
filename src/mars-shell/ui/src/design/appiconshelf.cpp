#include "appiconshelf.h"

#include "appiconpicture.h"
#include "tintedicons.h"

#include <QBuffer>
#include <QFile>
#include <QImageReader>
#include <QMutexLocker>
#include <QStringList>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace {

constexpr qsizetype kIdParts = 5;
constexpr int kMostSide = 1024;
constexpr int kJudgedKept = 512;
constexpr qsizetype kKibibyte = 1024;
constexpr qsizetype kPicturesKeptKib = 4096;
constexpr auto kBase64 = QByteArray::Base64UrlEncoding | QByteArray::OmitTrailingEquals;

QImage decoded(QImageReader &reader)
{
    const QSize own = reader.size();
    if (reader.supportsOption(QImageIOHandler::ScaledSize) && own.isValid())
        reader.setScaledSize(own.scaled(appicon::kJudgedSide, appicon::kJudgedSide,
                                        Qt::KeepAspectRatio));
    return appicon::squared(reader.read());
}

QImage pictureIn(const QString &path)
{
    QImageReader reader(path);
    return decoded(reader);
}

QImage pictureOf(QByteArray svg)
{
    QBuffer buffer(&svg);
    QImageReader reader(&buffer, "svg");
    return decoded(reader);
}

QImage inkedPictureIn(const QString &path)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
        return {};
    return pictureOf(appicon::inkedSvg(file.readAll()));
}

QImage logoNamed(const QString &logo)
{
    return logo.startsWith(u'/') ? pictureIn(logo) : pictureOf(TintedIcons::instance().svg(logo));
}

}

QString AppIconAsked::id() const
{
    return QStringList{look, QString::number(int(small)), QString::number(side),
                       QString::number(modified),
                       QString::fromLatin1(file.toUtf8().toBase64(kBase64))}
        .join(u'/');
}

AppIconAsked AppIconAsked::fromId(const QString &id)
{
    const QStringList parts = id.split(u'/');
    if (parts.size() != kIdParts)
        return {};
    return {.look = parts[0],
            .file = QString::fromUtf8(QByteArray::fromBase64(parts[4].toLatin1(), kBase64)),
            .modified = parts[3].toLongLong(),
            .side = std::clamp(parts[2].toInt(), 1, kMostSide),
            .small = parts[1].toInt() != 0};
}

AppIconShelf &AppIconShelf::instance()
{
    static AppIconShelf shelf;
    return shelf;
}

AppIconShelf::AppIconShelf() : m_pictures(kPicturesKeptKib), m_judged(kJudgedKept) {}

bool AppIconShelf::holds(const QString &id)
{
    const QMutexLocker locked(&m_lock);
    return m_pictures.contains(id);
}

QImage AppIconShelf::picture(const AppIconAsked &asked)
{
    const QString id = asked.id();
    {
        const QMutexLocker locked(&m_lock);
        if (const QImage *kept = m_pictures.object(id))
            return *kept;
    }
    const QImage picture = drawn(asked);
    const QMutexLocker locked(&m_lock);
    m_pictures.insert(id, new QImage(picture),
                      std::max(qsizetype(1), picture.sizeInBytes() / kKibibyte));
    return picture;
}

QImage AppIconShelf::drawn(const AppIconAsked &asked)
{
    if (asked.look == u"tile")
        return appicon::blankTile(asked.side);
    if (asked.look == u"logo") {
        const QImage logo = logoNamed(asked.file);
        return logo.isNull() ? QImage() : appicon::logoInks(logo, asked.side, asked.small);
    }
    const bool own = asked.look == u"own";
    const QImage icon = own ? inkedPictureIn(asked.file) : pictureIn(asked.file);
    if (icon.isNull())
        return {};
    const Judged seen = judged(asked, icon);
    if (seen.verdict.drawn.isEmpty())
        return {};
    const appicon::Verdict verdict = asked.small ? appicon::enlarged(seen.verdict) : seen.verdict;
    if (own)
        return appicon::inks(icon, verdict, asked.side);
    if (asked.look == u"tinted")
        return appicon::tintedInks(icon, verdict, asked.side);
    return appicon::original(icon, verdict, seen.ground, asked.side);
}

AppIconShelf::Judged AppIconShelf::judged(const AppIconAsked &asked, const QImage &icon)
{
    const QString key = asked.file + u'|' + QString::number(asked.modified);
    {
        const QMutexLocker locked(&m_lock);
        if (const Judged *known = m_judged.object(key))
            return *known;
    }
    const appicon::Verdict verdict = appicon::verdictOn(icon);
    const Judged fresh{verdict, verdict.fit == appicon::Fit::Contain ? appicon::tileColor(icon)
                                                                     : appicon::meanColor(icon)};
    const QMutexLocker locked(&m_lock);
    m_judged.insert(key, new Judged(fresh));
    return fresh;
}
