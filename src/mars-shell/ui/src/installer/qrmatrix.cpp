#include "qrmatrix.h"

#include <QCoreApplication>
#include <QJSEngine>
#include <memory>
#include <qrencode.h>

namespace {

constexpr int kAnyVersion = 0;
constexpr int kCaseSensitive = 1;
constexpr unsigned char kDarkModule = 0x01;

struct FreeQrCode {
    void operator()(QRcode *code) const { QRcode_free(code); }
};

}

QrMatrix *QrMatrix::create(QQmlEngine *, QJSEngine *)
{
    static QrMatrix *matrix = new QrMatrix(QCoreApplication::instance());
    QJSEngine::setObjectOwnership(matrix, QJSEngine::CppOwnership);
    return matrix;
}

QrMatrix::QrMatrix(QObject *parent) : QObject(parent) {}

QStringList QrMatrix::rowsOf(const QString &text) const
{
    if (text.isEmpty())
        return {};
    QByteArray bytes = text.toUtf8();
    const std::unique_ptr<QRcode, FreeQrCode> code(
        QRcode_encodeString(bytes.constData(), kAnyVersion, QR_ECLEVEL_M, QR_MODE_8, kCaseSensitive));
    bytes.fill('\0');
    if (!code)
        return {};
    QStringList rows;
    rows.reserve(code->width);
    for (int y = 0; y < code->width; ++y) {
        QString row(code->width, u' ');
        for (int x = 0; x < code->width; ++x)
            if (code->data[y * code->width + x] & kDarkModule)
                row[x] = u'#';
        rows.append(row);
    }
    return rows;
}
