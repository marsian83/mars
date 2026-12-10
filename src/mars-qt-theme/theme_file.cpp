#include "theme_file.h"

#include <QtCore/QDir>
#include <QtCore/QFile>
#include <QtCore/QFileSystemWatcher>

#include <chrono>

namespace mars {

using namespace Qt::StringLiterals;

namespace {

constexpr std::chrono::milliseconds kRenderBurst{50};

QString themeFolder()
{
    return QDir::homePath() + "/.config/mars/theme"_L1;
}

QByteArray readThemeFile()
{
    QFile file(themeFolder() + "/qt.json"_L1);
    return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
}

}

ThemeFile::ThemeFile(std::function<void()> changed)
    : m_changed(std::move(changed)), m_content(readThemeFile())
{
    m_settled.setSingleShot(true);
    m_settled.setInterval(kRenderBurst);
    connect(&m_settled, &QTimer::timeout, this, [this] { readAgain(); });

    // Qt makes the platform theme before its event dispatcher, which a watcher needs.
    QMetaObject::invokeMethod(this, [this] { watch(); }, Qt::QueuedConnection);
}

void ThemeFile::watch()
{
    if (!QDir(themeFolder()).exists())
        return;
    auto *watcher = new QFileSystemWatcher({themeFolder()}, this);
    connect(watcher, &QFileSystemWatcher::directoryChanged, this, [this] { m_settled.start(); });
    readAgain();
}

void ThemeFile::readAgain()
{
    const QByteArray content = readThemeFile();
    if (content == m_content)
        return;
    m_content = content;
    m_changed();
}

}
