#include <QFileInfo>
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlExtensionPlugin>
#include <QQuickWindow>
#include <QSocketNotifier>
#include <QSurfaceFormat>
#include <csignal>
#include <cstdio>
#include <cstring>
#include <optional>
#include <sys/socket.h>
#include <unistd.h>

#include "core/client.h"
#include "design/icons.h"
#include "installer/installerapp.h"
#include "motion/spring.h"
#include "shell/arguments.h"
#include "shell/desktopapplication.h"
#include "shell/enginesetup.h"
#include "shell/instancelock.h"
#include "shell/keyboardfocus.h"
#include "shell/measurementswitches.h"
#include "shell/qmlhotreload.h"
#include "shell/reducemotion.h"
#include "shell/shell.h"

Q_IMPORT_QML_PLUGIN(Mars_KitPlugin)

using namespace Qt::StringLiterals;

namespace {

constexpr int kExitUsage = 2;
constexpr bool kRigBuild = MARS_UI_RIG;
constexpr auto kAppIdPrefix = u"com.marslinux.";

int signalPipe[2];

void onSignal(int signal)
{
    const char byte = char(signal);
    (void)!::write(signalPipe[1], &byte, 1);
}

QString runtimeDir()
{
    const QByteArray dir = qgetenv("XDG_RUNTIME_DIR");
    return dir.isEmpty() ? u"/run/user/%1"_s.arg(::getuid()) : QString::fromLocal8Bit(dir);
}

enum class SessionBus { Unused, ServesApplication };

struct Process
{
    QString lockFile, desktopFile, coreRole, root;
    SessionBus sessionBus = SessionBus::Unused;
};

Process processOf(const Arguments &arguments)
{
    const QString devSuffix = arguments.shell.profile == u"dev" ? u".next-dev"_s : QString();
    if (arguments.app == u"settings")
        return {u"settings.pid"_s, kAppIdPrefix + u"settings"_s + devSuffix, u"ctl"_s,
                u"SettingsApp"_s};
    if (arguments.app == u"files")
        return {u"files.pid"_s, kAppIdPrefix + u"files"_s + devSuffix, u"ctl"_s, u"ExplorerApp"_s};
    if (arguments.app == u"viewer")
        return {u"viewer.pid"_s, kAppIdPrefix + u"viewer"_s + devSuffix, u"ctl"_s, u"ViewerApp"_s};
    if (arguments.app == u"store")
        return {u"store.pid"_s, kAppIdPrefix + u"store"_s + devSuffix, u"ctl"_s, u"StoreApp"_s};
    if (arguments.app == u"calculator")
        return {u"calculator.pid"_s, kAppIdPrefix + u"calculator"_s + devSuffix, u"ctl"_s,
                u"CalculatorApp"_s, SessionBus::ServesApplication};
    return {u"ui.pid"_s, kAppIdPrefix + u"shell"_s + devSuffix, u"ui"_s, u"Main"_s};
}

void setQtEnvironment()
{
    qputenv("QT_WAYLAND_DISABLE_WINDOWDECORATION", "1");
    if (!kRigBuild || !qEnvironmentVariableIsSet("QT_QPA_PLATFORM"))
        qputenv("QT_QPA_PLATFORM", "wayland");
    if (!qEnvironmentVariableIsSet("QSG_RENDER_LOOP"))
        qputenv("QSG_RENDER_LOOP", "threaded");
    qputenv("QSG_NO_DEPTH_BUFFER", "1");
    qputenv("QSG_NO_STENCIL_BUFFER", "1");
    qputenv("QSG_RHI_DISABLE_DISK_CACHE", "1");
    if (!qEnvironmentVariableIsSet("QSG_ATLAS_WIDTH")) {
        qputenv("QSG_ATLAS_WIDTH", "512");
        qputenv("QSG_ATLAS_HEIGHT", "512");
    }
    qputenv("QT_FORCE_STDERR_LOGGING", "1");
    qunsetenv("QT_STYLE_OVERRIDE");
    qunsetenv("QT_PLUGIN_PATH");
    qunsetenv("LD_PRELOAD");
    qunsetenv("PYTHONPATH");
}

void setSurfaceDefaults()
{
    QQuickWindow::setDefaultAlphaBuffer(true);
    if (const auto swapInterval = MeasurementSwitches::get().swapInterval) {
        QSurfaceFormat format = QSurfaceFormat::defaultFormat();
        format.setSwapInterval(*swapInterval);
        QSurfaceFormat::setDefaultFormat(format);
    }
    QQuickWindow::setTextRenderType(QQuickWindow::NativeTextRendering);
}

void exitOnSignals(QGuiApplication &app, QSocketNotifier &notifier)
{
    for (int signal : {SIGTERM, SIGINT, SIGHUP})
        std::signal(signal, onSignal);
    QObject::connect(&notifier, &QSocketNotifier::activated, &app, [] {
        char byte;
        if (::read(signalPipe[0], &byte, 1) == 1)
            QCoreApplication::exit(0);
    });
}

}

int main(int argc, char **argv)
{
    if (argc > 1 && !std::strcmp(argv[1], "installer")) {
        int installerArgc = argc - 1;
        return installerMain(installerArgc, argv + 1);
    }
    const std::optional<Arguments> arguments = parseArguments(argc, argv);
    if (!arguments) {
        printUsage();
        return kExitUsage;
    }
    const Process process = processOf(*arguments);
    const bool dev = arguments->shell.profile == u"dev";
    const QString coreDir = dev ? runtimeDir() + u"/mars-dev"_s
                                : qEnvironmentVariable("MARS_CORE_DIR", runtimeDir() + u"/mars"_s);
    const QString socket =
        arguments->socket.isEmpty() ? coreDir + u"/core.sock"_s : arguments->socket;
    const bool besideSocket = dev || process.root != u"Main";
    const bool servesApplication = process.sessionBus == SessionBus::ServesApplication;
    if (!holdInstanceLock(besideSocket ? QFileInfo(socket).absolutePath() : coreDir,
                          process.lockFile))
        return servesApplication ? raiseRunningInstance(argc, argv, process.desktopFile) : 0;

    setQtEnvironment();
    setSurfaceDefaults();
    QGuiApplication::setDesktopSettingsAware(false);
    QGuiApplication app(argc, argv);
    app.setApplicationName(u"mars-ui"_s);
    QGuiApplication::setDesktopFileName(process.desktopFile);
    app.setQuitOnLastWindowClosed(false);

    ::socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, signalPipe);
    QSocketNotifier notifier(signalPipe[0], QSocketNotifier::Read);
    exitOnSignals(app, notifier);
    forgetFocusOnceTheKeyboardIsGone();

    Feels::load();
    Shell::instance()->configure(arguments->shell);
    CoreClient::instance()->start(socket, process.coreRole);
    followReduceMotion();
    if (servesApplication)
        DesktopApplication::instance()->serve(process.desktopFile);

    IconTheme::setup();
    QQmlApplicationEngine engine;
    setUpEngine(engine);
    QObject::connect(
        &engine, &QQmlApplicationEngine::objectCreationFailed, &app,
        [] { QCoreApplication::exit(1); }, Qt::QueuedConnection);
    QObject::connect(
        &engine, &QQmlEngine::quit, &app, [] { QCoreApplication::exit(0); }, Qt::QueuedConnection);
    if (QmlHotReload::requested()) {
        QmlHotReload reload(&engine, process.root, &app);
        if (!reload.start())
            return 1;
        return app.exec();
    }
    engine.loadFromModule(u"Mars"_s, process.root);
    return app.exec();
}
