#include <QDirIterator>
#include <QFileInfo>
#include <QFontDatabase>
#include <QGuiApplication>
#include <QHash>
#include <QIcon>
#include <QPointer>
#include <QQmlEngine>
#include <QQmlAbstractUrlInterceptor>
#include <QQmlComponent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QScreen>
#include <emscripten.h>
#include <qpa/qwindowsysteminterface.h>
#include <emscripten/bind.h>
#include <string>

#include "core/client.h"
#include "design/icons.h"
#include "motion/spring.h"
#include "shell/enginesetup.h"
#include "shell/shell.h"
#include "shell/webdesktop.h"
#include "web/terminalview.h"

using namespace Qt::StringLiterals;

namespace {

QQmlEngine *g_engine = nullptr;

class FileOverHttp : public QQmlAbstractUrlInterceptor
{
public:
    explicit FileOverHttp(QString origin) : m_origin(std::move(origin)) {}

    QUrl intercept(const QUrl &url, DataType type) override
    {
        if (type != UrlString || url.scheme() != u"file" || QFileInfo::exists(url.toLocalFile()))
            return url;
        QUrl over(m_origin + u"/fs"_s + url.path(QUrl::FullyEncoded));
        over.setQuery(url.query());
        return over;
    }

private:
    QString m_origin;
};

QString pageOrigin()
{
    char *origin = static_cast<char *>(EM_ASM_PTR({ return stringToNewUTF8(new URL(".", location.href).href.slice(0, -1)); }));
    const QString text = QString::fromUtf8(origin);
    free(origin);
    return text;
}

QHash<QString, QPointer<QObject>> &openApps()
{
    static QHash<QString, QPointer<QObject>> apps;
    return apps;
}

QString rootOf(const QString &app)
{
    if (app == u"settings")
        return u"SettingsApp"_s;
    if (app == u"store")
        return u"StoreApp"_s;
    if (app == u"terminal")
        return u"WebTerminal"_s;
    return {};
}

void openNow(const QString &app, const QString &page)
{
    const QString root = rootOf(app);
    if (root.isEmpty() || !g_engine)
        return;
    if (app == u"terminal") {
        QQmlComponent component(g_engine, u"Mars"_s, root);
        QObject *made = component.create();
        if (!made) {
            Shell::instance()->log(component.errorString());
            return;
        }
        QObject::connect(made, SIGNAL(closed()), made, SLOT(deleteLater()));
        return;
    }
    QPointer<QObject> &open = openApps()[app];
    if (!open) {
        QQmlComponent component(g_engine, u"Mars"_s, root);
        open = component.create();
        if (!open) {
            Shell::instance()->log(component.errorString());
            return;
        }
    } else {
        open->setProperty("shown", true);
        QMetaObject::invokeMethod(open, "raise", Q_ARG(QString, QString()));
    }
    if (page.isEmpty())
        return;
    if (open->metaObject()->indexOfMethod("show(QString,QString)") >= 0) {
        QMetaObject::invokeMethod(open, "show", Q_ARG(QString, page), Q_ARG(QString, QString()));
        return;
    }
    const auto children = open->findChildren<QObject *>();
    for (QObject *child : children) {
        if (child->metaObject()->indexOfMethod("typeIntoSearch(QString)") < 0)
            continue;
        QMetaObject::invokeMethod(child, "clearSearch");
        QMetaObject::invokeMethod(child, "typeIntoSearch", Q_ARG(QString, page));
        return;
    }
}

void openApp(const std::string &app, const std::string &page)
{
    const QString name = QString::fromStdString(app);
    const QString section = QString::fromStdString(page);
    QMetaObject::invokeMethod(qApp, [name, section] { openNow(name, section); },
                              Qt::QueuedConnection);
}

void loadFonts()
{
    QDirIterator fonts(u":/webfonts"_s);
    while (fonts.hasNext())
        QFontDatabase::addApplicationFont(fonts.next());
    QGuiApplication::setFont(QFont(u"Geist"_s));
}

}

void testQml(const std::string &qml)
{
    const QByteArray text = QByteArray::fromStdString(qml);
    QMetaObject::invokeMethod(qApp, [text] {
        QQmlComponent component(g_engine);
        component.setData(text, QUrl(u"test.qml"_s));
        QObject *made = component.create();
        Shell::instance()->log(made ? u"test made"_s : component.errorString());
        if (auto *item = qobject_cast<QQuickItem *>(made))
            item->setParentItem(WebDesktop::instance()->layer(WebDesktop::Overlay));
    }, Qt::QueuedConnection);
}

void dispatchPanel(const std::string &verb, const std::string &panel)
{
    QMetaObject::invokeMethod(Shell::instance(), [v = QString::fromStdString(verb), p = QString::fromStdString(panel)] {
        Shell::instance()->dispatch(v, p);
    }, Qt::QueuedConnection);
}

int qInitResources_wasmfonts()
{
    return 1;
}

int qCleanupResources_wasmfonts()
{
    return 1;
}

void pressKey(int key, int modifiers)
{
    QMetaObject::invokeMethod(WebDesktop::instance(), [key, modifiers] {
        WebDesktop::instance()->altBinding(key, Qt::KeyboardModifiers(modifiers));
    }, Qt::QueuedConnection);
}

void followSwipe(double shift)
{
    QMetaObject::invokeMethod(WebDesktop::instance(), [shift] { WebDesktop::instance()->followSwipe(shift); }, Qt::QueuedConnection);
}

void showWorkspace(int number)
{
    QMetaObject::invokeMethod(WebDesktop::instance(), [number] { WebDesktop::instance()->setWorkspace(number); }, Qt::QueuedConnection);
}

std::string listWindows()
{
    return WebDesktop::instance()->windowsJson().toStdString();
}

void focusWindow(const std::string &address)
{
    QMetaObject::invokeMethod(WebDesktop::instance(), [a = QString::fromStdString(address)] { WebDesktop::instance()->focusWindow(a); }, Qt::QueuedConnection);
}

void moveWindow(const std::string &address, int number)
{
    QMetaObject::invokeMethod(WebDesktop::instance(), [a = QString::fromStdString(address), number] { WebDesktop::instance()->moveWindow(a, number); }, Qt::QueuedConnection);
}

void pressWindow(double x, double y)
{
    QMetaObject::invokeMethod(WebDesktop::instance(), [x, y] { WebDesktop::instance()->pressAt(QPointF(x, y)); }, Qt::QueuedConnection);
}

void wheelAt(double x, double y, int dx, int dy, int phase)
{
    QScreen *screen = QGuiApplication::primaryScreen();
    if (!screen)
        return;
    const QPointF global = QPointF(screen->geometry().topLeft()) + QPointF(x, y);
    QWindow *window = QGuiApplication::topLevelAt(global.toPoint());
    if (!window)
        return;
    const Qt::ScrollPhase phases[] = { Qt::ScrollBegin, Qt::ScrollUpdate, Qt::ScrollEnd };
    const QPoint pixels(dx, dy);
    QWindowSystemInterface::handleWheelEvent(window, global - QPointF(window->geometry().topLeft()), global, pixels, pixels,
                                             Qt::NoModifier, phases[qBound(0, phase, 2)], Qt::MouseEventNotSynthesized);
}

void setGaps(int inner, int outer)
{
    QMetaObject::invokeMethod(WebDesktop::instance(), [inner, outer] { WebDesktop::instance()->setGaps(inner, outer); }, Qt::QueuedConnection);
}

EMSCRIPTEN_BINDINGS(mars_apps)
{
    emscripten::function("marsGaps", &setGaps);
    emscripten::function("marsPress", &pressWindow);
    emscripten::function("marsWheel", &wheelAt);
    emscripten::function("marsTermFrame", &TerminalView::frame);
    emscripten::function("marsTermEnded", &TerminalView::ended);
    emscripten::function("marsWindows", &listWindows);
    emscripten::function("marsFocusWindow", &focusWindow);
    emscripten::function("marsMoveWindow", &moveWindow);
    emscripten::function("marsWorkspace", &showWorkspace);
    emscripten::function("marsSwipe", &followSwipe);
    emscripten::function("marsKey", &pressKey);
    emscripten::function("marsPanel", &dispatchPanel);
    emscripten::function("marsOpen", &openApp);
    emscripten::function("marsTest", &testQml);
}

int main(int argc, char **argv)
{
    qputenv("QSG_NO_DEPTH_BUFFER", "1");
    qputenv("QT_FORCE_STDERR_LOGGING", "1");
    qputenv("MARS_UI_KEEP_WINDOWS", "0");
    QGuiApplication::setDesktopSettingsAware(false);
    QGuiApplication app(argc, argv);
    app.setApplicationName(u"mars-ui"_s);
    app.setQuitOnLastWindowClosed(false);
    loadFonts();

    Feels::load();
    WebDesktop::instance();
    Shell::Options options;
    options.output = QGuiApplication::primaryScreen()->name();
    Shell::instance()->log(u"web screen '%1'"_s.arg(options.output));
    options.profile = u"live"_s;
    Shell::instance()->configure(options);
    CoreClient::instance()->start(u"mars-core"_s, u"ui"_s);

    IconTheme::setup();
    QIcon::setThemeSearchPaths({u":/icons"_s});
    QIcon::setThemeName(u"Adwaita"_s);
    static QQmlEngine engine;
    g_engine = &engine;
    QObject::disconnect(&engine, &QQmlEngine::quit, nullptr, nullptr);
    QObject::disconnect(&engine, &QQmlEngine::exit, nullptr, nullptr);
    QObject::connect(WebDesktop::instance(), &WebDesktop::openRequested, qApp, [](const QString &app) { openNow(app, QString()); });
    QObject::connect(&engine, &QQmlEngine::quit, WebDesktop::instance(), [] {
        if (WebDesktop::instance()->quitIsEcho())
            return;
        if (QQuickItem *app = WebDesktop::instance()->activeApp())
            WebDesktop::instance()->requestClose(app);
    }, Qt::QueuedConnection);
    setUpEngine(engine);
    static FileOverHttp overHttp(pageOrigin());
    engine.addUrlInterceptor(&overHttp);
    if (EM_ASM_INT({ return new URLSearchParams(location.search).has("bare") ? 1 : 0; }))
        return app.exec();
    QQmlComponent mainComponent(&engine, u"Mars"_s, u"Main"_s);
    static QObject *mainObject = mainComponent.create();
    if (!mainObject)
        Shell::instance()->log(mainComponent.errorString());
    return app.exec();
}
