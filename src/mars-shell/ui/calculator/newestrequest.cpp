#include "newestrequest.h"

#include <libqalculate/qalculate.h>

void NewestRequest::arrived(RequestKind kind, quint64 serial)
{
    const std::lock_guard lock(m_mutex);
    m_newest = serial;
    if (kind == RequestKind::Commit)
        m_newestCommit = serial;
    if (kind == RequestKind::Commit || m_runningKind == RequestKind::Live)
        abortRunningAnswer();
}

void NewestRequest::cancel(quint64 serial)
{
    const std::lock_guard lock(m_mutex);
    m_newest = serial;
    m_newestCommit = serial;
    abortRunningAnswer();
}

void NewestRequest::stopAll()
{
    const std::lock_guard lock(m_mutex);
    m_stopped = true;
    if (m_running)
        m_running->abort();
}

bool NewestRequest::startIfCurrent(Calculator &calculator, RequestKind kind, quint64 serial)
{
    const std::lock_guard lock(m_mutex);
    if (m_stopped || !isCurrent(kind, serial))
        return false;
    calculator.startControl();
    m_running = &calculator;
    m_runningKind = kind;
    return true;
}

void NewestRequest::finish(Calculator &calculator)
{
    const std::lock_guard lock(m_mutex);
    calculator.stopControl();
    m_running = nullptr;
}

bool NewestRequest::isCurrent(RequestKind kind, quint64 serial) const
{
    switch (kind) {
    case RequestKind::Live:
        return serial == m_newest;
    case RequestKind::Commit:
        return serial == m_newestCommit;
    case RequestKind::Store:
        return true;
    }
    Q_UNREACHABLE();
}

void NewestRequest::abortRunningAnswer()
{
    if (m_running && m_runningKind != RequestKind::Store)
        m_running->abort();
}
