#include "installer/installerapp.h"

#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQuickWindow>
#include <cstdio>
#include <cstring>
#include <optional>

#include "design/icons.h"
#include "installer/catalog.h"
#include "installer/engineclient.h"
#include "installer/handsfeed.h"
#include "installer/installerhost.h"
#include "installer/installerlook.h"
#include "motion/motion.h"
#include "motion/spring.h"
#include "shell/enginesetup.h"
#include "shell/qmlhotreload.h"
#include "shell/shell.h"

using namespace Qt::StringLiterals;

namespace {

constexpr int kExitUsage = 2;
constexpr bool kRigBuild = MARS_UI_RIG;
constexpr QStringView kEngineSocket = u"/run/mars-install/engine.sock";
constexpr QStringView kDataDir = u"/usr/share/mars";
constexpr QStringView kRoot = u"InstallerApp";

struct InstallerArguments
{
    QString socket = kEngineSocket.toString();
    QString data = kDataDir.toString();
    bool reducedMotion = false;
};

void printUsage()
{
    std::fprintf(stderr,
                 "usage: mars-ui installer [--socket PATH] [--data DIR] [--reduced-motion]\n");
}

std::optional<InstallerArguments> parseArguments(int argc, char **argv)
{
    InstallerArguments parsed;
    for (int i = 1; i < argc; ++i) {
        const char *name = argv[i];
        if (!std::strcmp(name, "--reduced-motion")) {
            parsed.reducedMotion = true;
            continue;
        }
        if (i + 1 >= argc)
            return std::nullopt;
        if (!std::strcmp(name, "--socket"))
            parsed.socket = QString::fromLocal8Bit(argv[++i]);
        else if (!std::strcmp(name, "--data"))
            parsed.data = QString::fromLocal8Bit(argv[++i]);
        else
            return std::nullopt;
    }
    return parsed;
}

void setQtEnvironment()
{
    qputenv("QT_WAYLAND_DISABLE_WINDOWDECORATION", "1");
    if (!kRigBuild || !qEnvironmentVariableIsSet("QT_QPA_PLATFORM"))
        qputenv("QT_QPA_PLATFORM", "wayland");
    qputenv("QSG_NO_DEPTH_BUFFER", "1");
    qputenv("QSG_NO_STENCIL_BUFFER", "1");
    qputenv("QT_FORCE_STDERR_LOGGING", "1");
    qunsetenv("QT_STYLE_OVERRIDE");
}

}

int installerMain(int &argc, char **argv)
{
    const std::optional<InstallerArguments> arguments = parseArguments(argc, argv);
    if (!arguments) {
        printUsage();
        return kExitUsage;
    }

    setQtEnvironment();
    QQuickWindow::setTextRenderType(QQuickWindow::NativeTextRendering);
    QGuiApplication::setDesktopSettingsAware(false);
    QGuiApplication app(argc, argv);
    app.setApplicationName(u"mars-installer"_s);
    QGuiApplication::setDesktopFileName(u"com.marslinux.installer"_s);

    Feels::load();
    Motion::instance()->setReduced(arguments->reducedMotion);
    InstallerHost::instance()->configure();
    InstallerLook::instance()->seed();
    InstallerCatalog::instance()->configure(arguments->data);
    EngineClient::instance()->start(arguments->socket);
    if (kRigBuild && qEnvironmentVariableIsSet("MARS_INSTALLER_HANDS")) {
        Shell::Options options;
        options.profile = u"dev"_s;
        Shell::instance()->configure(options);
        HandsFeed::instance()->listenToStandardInput();
    }

    IconTheme::setup();
    QQmlApplicationEngine engine;
    setUpEngine(engine);
    QObject::connect(
        &engine, &QQmlApplicationEngine::objectCreationFailed, &app,
        [] { QCoreApplication::exit(1); }, Qt::QueuedConnection);
    QObject::connect(
        &engine, &QQmlEngine::quit, &app, [] { QCoreApplication::exit(0); }, Qt::QueuedConnection);
    if (QmlHotReload::requested()) {
        QmlHotReload reload(&engine, kRoot.toString(), &app);
        if (!reload.start())
            return 1;
        return app.exec();
    }
    engine.loadFromModule(u"Mars"_s, kRoot.toString());
    return app.exec();
}
