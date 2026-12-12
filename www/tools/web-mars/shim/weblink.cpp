#include <QLocalSocket>

#include <QHash>
#include <QPointer>
#include <emscripten.h>
#include <emscripten/bind.h>
#include <string>

namespace {

QHash<int, QPointer<MarsLineSocket>> &links()
{
    static QHash<int, QPointer<MarsLineSocket>> all;
    return all;
}

int g_nextId = 1;

MarsLineSocket *linkOf(int id)
{
    return links().value(id).data();
}

void linkOpened(int id)
{
    if (MarsLineSocket *link = linkOf(id))
        QMetaObject::invokeMethod(link, [link] { link->opened(); }, Qt::QueuedConnection);
}

void linkData(int id, const std::string &text)
{
    if (MarsLineSocket *link = linkOf(id)) {
        const QByteArray bytes(text.data(), qsizetype(text.size()));
        QMetaObject::invokeMethod(link, [link, bytes] { link->received(bytes); },
                                  Qt::QueuedConnection);
    }
}

void linkClosed(int id)
{
    if (MarsLineSocket *link = linkOf(id))
        QMetaObject::invokeMethod(link, [link] { link->ended(); }, Qt::QueuedConnection);
}

}

EMSCRIPTEN_BINDINGS(mars_link)
{
    emscripten::function("marsLinkOpened", &linkOpened);
    emscripten::function("marsLinkData", &linkData);
    emscripten::function("marsLinkClosed", &linkClosed);
}

MarsLineSocket::MarsLineSocket(QObject *parent) : QIODevice(parent), m_id(g_nextId++)
{
    links().insert(m_id, this);
}

MarsLineSocket::~MarsLineSocket()
{
    links().remove(m_id);
    abort();
}

void MarsLineSocket::connectToServer(const QString &name)
{
    if (m_state != UnconnectedState)
        return;
    m_in.clear();
    setState(ConnectingState);
    const QByteArray path = name.toUtf8();
    const int ok = EM_ASM_INT({
        const link = globalThis.marsLink;
        if (!link || !link.open)
            return 0;
        link.open($0, UTF8ToString($1));
        return 1;
    }, m_id, path.constData());
    if (!ok)
        QMetaObject::invokeMethod(this, [this] { ended(); }, Qt::QueuedConnection);
}

void MarsLineSocket::opened()
{
    if (m_state != ConnectingState)
        return;
    open(QIODevice::ReadWrite | QIODevice::Unbuffered);
    setState(ConnectedState);
    Q_EMIT connected();
}

void MarsLineSocket::received(const QByteArray &bytes)
{
    if (m_state != ConnectedState)
        return;
    m_in.append(bytes);
    Q_EMIT readyRead();
}

void MarsLineSocket::ended()
{
    if (m_state == UnconnectedState)
        return;
    if (isOpen())
        close();
    m_in.clear();
    setState(UnconnectedState);
    Q_EMIT disconnected();
}

void MarsLineSocket::abort()
{
    if (m_state == UnconnectedState)
        return;
    EM_ASM({
        const link = globalThis.marsLink;
        if (link && link.close)
            link.close($0);
    }, m_id);
    ended();
}

void MarsLineSocket::setState(LocalSocketState state)
{
    if (state == m_state)
        return;
    m_state = state;
    Q_EMIT stateChanged(state);
}

qint64 MarsLineSocket::bytesAvailable() const
{
    return m_in.size() + QIODevice::bytesAvailable();
}

bool MarsLineSocket::canReadLine() const
{
    return m_in.contains('\n') || QIODevice::canReadLine();
}

qint64 MarsLineSocket::readData(char *data, qint64 maxSize)
{
    const qint64 n = std::min<qint64>(maxSize, m_in.size());
    memcpy(data, m_in.constData(), size_t(n));
    m_in.remove(0, n);
    return n;
}

qint64 MarsLineSocket::readLineData(char *data, qint64 maxSize)
{
    const qsizetype end = m_in.indexOf('\n');
    const qint64 want = end < 0 ? m_in.size() : end + 1;
    return readData(data, std::min(want, maxSize));
}

qint64 MarsLineSocket::writeData(const char *data, qint64 size)
{
    if (m_state != ConnectedState)
        return -1;
    EM_ASM({
        const link = globalThis.marsLink;
        if (link && link.send)
            link.send($0, UTF8ToString($1, $2));
    }, m_id, data, int(size));
    return size;
}
