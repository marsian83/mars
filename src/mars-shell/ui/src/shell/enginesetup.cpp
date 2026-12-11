#include "enginesetup.h"

#include <QCoreApplication>
#include <QQmlEngine>

#include "design/appiconimage.h"
#include "design/blurhashimage.h"
#include "design/icons.h"
#include "design/keptappiconimage.h"
#include "design/paletteimage.h"
#include "pdf/pdfpageimage.h"

using namespace Qt::StringLiterals;

namespace {

constexpr auto kInstalledQmlPlugins = u"/../lib/mars/qml";

}

void setUpEngine(QQmlEngine &engine)
{
    engine.addImportPath(QCoreApplication::applicationDirPath() + kInstalledQmlPlugins);
    engine.addImageProvider(u"icon"_s, new IconProvider);
    engine.addImageProvider(AppIconImageProvider::providerId(), new AppIconImageProvider);
    engine.addImageProvider(KeptAppIconImageProvider::providerId(), new KeptAppIconImageProvider);
    engine.addImageProvider(u"palette"_s, new PaletteImageProvider);
    engine.addImageProvider(u"blurhash"_s, new BlurHashImageProvider);
    engine.addImageProvider(PdfPageImageProvider::providerId(), new PdfPageImageProvider);
}
