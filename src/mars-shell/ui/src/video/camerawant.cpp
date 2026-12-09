#include "camerawant.h"

#include <QDir>
#include <QFileInfo>
#include <algorithm>
#include <cstdio>

namespace {

constexpr QLatin1StringView kServiceFolder("/run/mars-camera");
constexpr QLatin1StringView kControlName("control");
constexpr QByteArrayView kPreview("preview\t");
constexpr QByteArrayView kRefusal("err\t");
constexpr std::chrono::milliseconds kFirstRetry{1000};
constexpr std::chrono::milliseconds kLastRetry{30000};

QString controlSocket()
{
    return QDir(kServiceFolder).filePath(kControlName);
}

}

CameraWant::CameraWant(QObject *parent) : QObject(parent), m_retryAfter(kFirstRetry)
{
    m_retry.setSingleShot(true);
    connect(&m_retry, &QTimer::timeout, this, &CameraWant::reach);
    connect(&m_folderWatch, &QFileSystemWatcher::directoryChanged, this, [this] {
        watchService();
        const bool controlThere = QFileInfo::exists(controlSocket());
        if (controlThere && !m_controlThere) {
            m_retry.stop();
            m_retryAfter = kFirstRetry;
        }
        m_controlThere = controlThere;
        reach();
    });
    connect(&m_link, &QLocalSocket::connected, this, &CameraWant::asked);
    connect(&m_link, &QLocalSocket::readyRead, this, &CameraWant::heard);
    connect(&m_link, &QLocalSocket::disconnected, this, &CameraWant::dropped);
    connect(&m_link, &QLocalSocket::errorOccurred, this, [this] {
        if (!m_connected && !m_retry.isActive() &&
            m_link.state() == QLocalSocket::UnconnectedState)
            backOff();
    });
}

void CameraWant::hold(const QString &camera)
{
    if (camera == m_camera)
        return;
    letGo();
    m_camera = camera;
    m_retryAfter = kFirstRetry;
    m_controlThere = QFileInfo::exists(controlSocket());
    watchService();
    reach();
}

void CameraWant::letGo()
{
    m_camera.clear();
    m_retry.stop();
    watchService();
    m_link.abort();
    m_unread.clear();
    m_connected = false;
    m_offered = false;
}

void CameraWant::watchService()
{
    if (!m_folderWatch.directories().isEmpty())
        m_folderWatch.removePaths(m_folderWatch.directories());
    if (m_camera.isEmpty())
        return;
    const QFileInfo folder(kServiceFolder);
    m_folderWatch.addPath(folder.exists() ? folder.filePath() : folder.path());
}

void CameraWant::reach()
{
    if (m_camera.isEmpty() || m_retry.isActive() ||
        m_link.state() != QLocalSocket::UnconnectedState || !QFileInfo::exists(controlSocket()))
        return;
    m_unread.clear();
    m_connected = false;
    m_offered = false;
    m_link.connectToServer(controlSocket());
}

void CameraWant::backOff()
{
    m_retry.start(m_retryAfter);
    m_retryAfter = std::min(m_retryAfter * 2, kLastRetry);
}

void CameraWant::asked()
{
    m_connected = true;
    m_link.write(kPreview.toByteArray() + m_camera.toUtf8() + '\n');
}

void CameraWant::heard()
{
    m_unread += m_link.readAll();
    qsizetype end = m_unread.indexOf('\n');
    while (end >= 0) {
        const QByteArray line = m_unread.left(end);
        m_unread.remove(0, end + 1);
        if (line.startsWith(kRefusal)) {
            std::fprintf(stderr, "mars-ui: camera preview: %s\n",
                         line.mid(kRefusal.size()).constData());
            m_link.disconnectFromServer();
            return;
        }
        if (line.startsWith(kPreview)) {
            m_offered = true;
            m_retryAfter = kFirstRetry;
            Q_EMIT offered(QString::fromUtf8(line.mid(kPreview.size())));
        }
        end = m_unread.indexOf('\n');
    }
}

void CameraWant::dropped()
{
    m_connected = false;
    if (m_camera.isEmpty())
        return;
    Q_EMIT withdrawn();
    if (m_offered)
        reach();
    else
        backOff();
}
