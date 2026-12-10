#include "repairterminal.h"

#include <QCoreApplication>
#include <QJSEngine>

namespace {

constexpr QStringView kTerminal = u"/usr/bin/foot";
constexpr QStringView kEndOfOptions = u"--";

}

RepairTerminal *RepairTerminal::create(QQmlEngine *, QJSEngine *)
{
    static RepairTerminal *terminal = new RepairTerminal(QCoreApplication::instance());
    QJSEngine::setObjectOwnership(terminal, QJSEngine::CppOwnership);
    return terminal;
}

RepairTerminal::RepairTerminal(QObject *parent) : QObject(parent) {}

void RepairTerminal::run(const QStringList &command)
{
    if (m_terminal || command.isEmpty())
        return;
    auto *terminal = new QProcess(this);
    m_terminal = terminal;
    terminal->setProcessChannelMode(QProcess::ForwardedChannels);
    connect(terminal, &QProcess::finished, this, [this, terminal] { ended(terminal, true); });
    connect(terminal, &QProcess::errorOccurred, this, [this, terminal](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart)
            ended(terminal, false);
    });
    terminal->start(kTerminal.toString(), QStringList{kEndOfOptions.toString()} + command);
    Q_EMIT runningChanged();
}

void RepairTerminal::ended(QProcess *terminal, bool started)
{
    m_terminal = nullptr;
    terminal->deleteLater();
    Q_EMIT runningChanged();
    if (!started)
        Q_EMIT failedToStart();
}
