#include "livekeyboard.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QJSEngine>
#include <climits>
#include <cstdio>

using namespace Qt::StringLiterals;

namespace {

constexpr QStringView kSwaymsg = u"swaymsg";
constexpr QStringView kInputDevices = u"/sys/class/input";
constexpr int kCopilotTriggerCode = 193;
constexpr int kLetterACode = 30;
constexpr int kBusUsb = 0x03;
constexpr int kBusBluetooth = 0x05;
constexpr int kHexBase = 16;
constexpr int kBitsPerWord = int(sizeof(unsigned long) * CHAR_BIT);

QString switchCommand(const QString &layout, const QString &variant)
{
    const QString input = u"input type:keyboard "_s;
    QString command = input + u"xkb_variant \"\"; "_s + input + u"xkb_layout "_s + layout;
    if (!variant.isEmpty())
        command += u"; "_s + input + u"xkb_variant "_s + variant;
    return command;
}

QString firstLine(const QString &path)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
        return {};
    return QString::fromUtf8(file.readLine()).trimmed();
}

bool sendsKey(const QString &bitmap, int code)
{
    const QStringList words = bitmap.split(u' ', Qt::SkipEmptyParts);
    const qsizetype word = words.size() - 1 - code / kBitsPerWord;
    if (word < 0)
        return false;
    bool read = false;
    const qulonglong bits = words.at(word).toULongLong(&read, kHexBase);
    return read && ((bits >> (code % kBitsPerWord)) & 1U);
}

QString compositorName(QString kernelName)
{
    kernelName.replace(u' ', u'-');
    return kernelName.toLower();
}

int copilotLikelihood(const QDir &device)
{
    const QString keys = firstLine(device.filePath(u"capabilities/key"_s));
    const bool trigger = sendsKey(keys, kCopilotTriggerCode);
    if (!trigger && !sendsKey(keys, kLetterACode))
        return 0;
    bool read = false;
    const int bus = firstLine(device.filePath(u"id/bustype"_s)).toInt(&read, kHexBase);
    const bool builtIn = read && bus != kBusUsb && bus != kBusBluetooth;
    return 1 + (trigger ? 2 : 0) + (builtIn ? 1 : 0);
}

QString copilotKeyboard()
{
    const QDir inputs(kInputDevices.toString());
    QString best;
    int bestLikelihood = 0;
    const QStringList devices = inputs.entryList({u"input*"_s}, QDir::Dirs | QDir::NoDotAndDotDot);
    for (const QString &entry : devices) {
        const QDir device(inputs.filePath(entry));
        const int likelihood = copilotLikelihood(device);
        if (likelihood <= bestLikelihood)
            continue;
        const QString name = firstLine(device.filePath(u"name"_s));
        if (name.isEmpty())
            continue;
        best = compositorName(name);
        bestLikelihood = likelihood;
    }
    return best;
}

}

LiveKeyboard *LiveKeyboard::create(QQmlEngine *, QJSEngine *)
{
    static LiveKeyboard *keyboard = new LiveKeyboard(QCoreApplication::instance());
    QJSEngine::setObjectOwnership(keyboard, QJSEngine::CppOwnership);
    return keyboard;
}

LiveKeyboard::LiveKeyboard(QObject *parent) : QObject(parent)
{
    m_reader.start([this] {
        QMetaObject::invokeMethod(
            this, [this, device = copilotKeyboard()] { setCopilotDevice(device); },
            Qt::QueuedConnection);
    });
}

void LiveKeyboard::use(const QString &layout, const QString &variant)
{
    m_wanted = {layout, variant};
    if (!m_switcher)
        switchToWanted();
}

void LiveKeyboard::switchToWanted()
{
    if (m_wanted == m_applied || m_wanted.layout.isEmpty())
        return;
    const Layout wanted = m_wanted;
    auto *process = new QProcess(this);
    m_switcher = process;
    process->setProcessChannelMode(QProcess::ForwardedErrorChannel);
    process->setStandardOutputFile(QProcess::nullDevice());
    const auto settle = [this, process, wanted](bool switched) {
        if (!switched)
            std::fprintf(stderr, "mars-installer: swaymsg could not switch to %s\n",
                         qPrintable(wanted.layout));
        m_applied = wanted;
        m_switcher = nullptr;
        process->deleteLater();
        switchToWanted();
    };
    connect(process, &QProcess::finished, this,
            [settle](int exitCode, QProcess::ExitStatus status) {
                settle(exitCode == 0 && status == QProcess::NormalExit);
            });
    connect(process, &QProcess::errorOccurred, this, [settle](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart)
            settle(false);
    });
    process->start(kSwaymsg.toString(), {switchCommand(wanted.layout, wanted.variant)});
}

void LiveKeyboard::setCopilotDevice(const QString &device)
{
    if (m_copilotDevice == device)
        return;
    m_copilotDevice = device;
    Q_EMIT copilotDeviceChanged();
}
