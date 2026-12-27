#include "tilerows.h"

#include <QList>
#include <QRectF>
#include <algorithm>

namespace {

struct Look
{
    qreal gap;
    qreal around;
    qreal below;
    qreal tallest;
    qreal least;
    qreal step;
    qreal narrow;
    qreal wide;
};

struct Rows
{
    QList<QRectF> places;
    QList<qreal> widths;
    QList<int> rowOf;
    qreal pictureHeight = 0;
    qreal rowHeight = 0;
    qreal height = 0;
};

Rows rowsAt(const QList<QSizeF> &sizes, qreal pictureHeight, qreal roomWidth, const Look &look)
{
    Rows rows;
    rows.pictureHeight = pictureHeight;
    rows.rowHeight = look.around / 2 + pictureHeight + look.below;
    rows.widths = {-look.gap};
    for (const QSizeF &size : sizes) {
        const qreal natural =
            pictureHeight * std::max(size.width(), 1.0) / std::max(size.height(), 1.0);
        const qreal width =
            qRound(std::clamp(natural, pictureHeight * look.narrow, pictureHeight * look.wide)) +
            look.around;
        if (rows.widths.last() > 0 && rows.widths.last() + look.gap + width > roomWidth)
            rows.widths.append(-look.gap);
        const int row = int(rows.widths.size()) - 1;
        rows.places.append(QRectF(rows.widths.last() + look.gap, row * (rows.rowHeight + look.gap),
                                  width, rows.rowHeight));
        rows.rowOf.append(row);
        rows.widths.last() += look.gap + width;
    }
    rows.height = rows.widths.size() * (rows.rowHeight + look.gap) - look.gap;
    return rows;
}

}

QVariantMap TileRows::plan(const QVariantList &sizes, QSizeF room, const QVariantMap &look) const
{
    const auto number = [&look](const char *name) {
        return look.value(QLatin1String(name)).toReal();
    };
    const Look read{number("gap"),   number("around"), number("below"),  number("tallest"),
                    number("least"), number("step"),   number("narrow"), number("wide")};
    QList<QSizeF> windows;
    for (const QVariant &size : sizes)
        windows.append(size.toSizeF());

    Rows rows = rowsAt(windows, read.tallest, room.width(), read);
    const auto crowded = [&] {
        return rows.height > room.height() ||
               (rows.widths.size() > 1 && rows.pictureHeight > read.least);
    };
    while (read.step > 0 && rows.pictureHeight > 2 * read.step && crowded())
        rows = rowsAt(windows, rows.pictureHeight - read.step, room.width(), read);

    const qreal widest = std::max(0.0, *std::max_element(rows.widths.cbegin(), rows.widths.cend()));
    QVariantList places;
    for (qsizetype i = 0; i < rows.places.size(); ++i)
        places.append(rows.places[i].translated((widest - rows.widths[rows.rowOf[i]]) / 2, 0));
    return {{QStringLiteral("pictureHeight"), rows.pictureHeight},
            {QStringLiteral("places"), places},
            {QStringLiteral("width"), widest},
            {QStringLiteral("height"), rows.height}};
}
