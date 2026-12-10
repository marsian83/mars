#include "installerhost.h"

#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QFile>
#include <QJSEngine>
#include <QOpenGLContext>
#include <QOpenGLFunctions>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <cstdio>

using namespace Qt::StringLiterals;

namespace {

constexpr QLatin1StringView kSoftwareRenderers[] = {QLatin1StringView("llvmpipe"),
                                                    QLatin1StringView("softpipe"),
                                                    QLatin1StringView("swrast")};

constexpr QStringView kMemoryInfo = u"/proc/meminfo";
constexpr QStringView kProcessorInfo = u"/proc/cpuinfo";
constexpr qint64 kDictationLeastMemoryKib = 7LL * 1024 * 1024;

QByteArray lineStarting(const QString &path, QByteArrayView start)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
        return {};
    while (!file.atEnd()) {
        const QByteArray line = file.readLine();
        if (line.startsWith(start))
            return line;
    }
    return {};
}

bool dictationRunsHere()
{
    const QList<QByteArray> memory =
        lineStarting(kMemoryInfo.toString(), "MemTotal:").simplified().split(' ');
    const qint64 memoryKib = memory.value(1).toLongLong();
    const QList<QByteArray> flags =
        lineStarting(kProcessorInfo.toString(), "flags").simplified().split(' ');
    return memoryKib >= kDictationLeastMemoryKib && flags.contains("avx2");
}

bool drawnBySoftware()
{
    QOpenGLContext *context = QOpenGLContext::currentContext();
    if (!context)
        return false;
    const auto *renderer =
        reinterpret_cast<const char *>(context->functions()->glGetString(GL_RENDERER));
    if (!renderer)
        return false;
    const QLatin1StringView name(renderer);
    for (const QLatin1StringView software : kSoftwareRenderers)
        if (name.contains(software, Qt::CaseInsensitive))
            return true;
    return false;
}

}

InstallerHost *InstallerHost::instance()
{
    static InstallerHost *host = new InstallerHost(QCoreApplication::instance());
    return host;
}

InstallerHost *InstallerHost::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(instance(), QJSEngine::CppOwnership);
    return instance();
}

InstallerHost::InstallerHost(QObject *parent) : QObject(parent) {}

void InstallerHost::configure(bool reducedMotion)
{
    m_reducedMotion = reducedMotion;
    m_dictationFits = dictationRunsHere();
}

void InstallerHost::watch(QQuickWindow *window)
{
    if (!window)
        return;
    if (window->graphicsApi() == QSGRendererInterface::Software) {
        setSoftwareRendering(true);
        return;
    }
    connect(
        window, &QQuickWindow::sceneGraphInitialized, this,
        [this, window] {
            if (window->graphicsApi() != QSGRendererInterface::OpenGL)
                return;
            const bool software = drawnBySoftware();
            QMetaObject::invokeMethod(
                this, [this, software] { setSoftwareRendering(software); }, Qt::QueuedConnection);
        },
        Qt::DirectConnection);
}

void InstallerHost::powerOff()
{
    QDBusMessage call = QDBusMessage::createMethodCall(
        u"org.freedesktop.login1"_s, u"/org/freedesktop/login1"_s,
        u"org.freedesktop.login1.Manager"_s, u"PowerOff"_s);
    call << false;
    auto *watcher =
        new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(call), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this](QDBusPendingCallWatcher *finished) {
                const QDBusPendingReply<> reply = *finished;
                if (reply.isError()) {
                    std::fprintf(stderr, "mars-installer: power off refused: %s\n",
                                 qPrintable(reply.error().message()));
                    Q_EMIT powerOffRefused();
                }
                finished->deleteLater();
            });
}

void InstallerHost::setSoftwareRendering(bool software)
{
    if (m_softwareRendering == software)
        return;
    m_softwareRendering = software;
    Q_EMIT softwareRenderingChanged();
}
