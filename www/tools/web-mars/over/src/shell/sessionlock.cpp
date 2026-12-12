#include "sessionlock.h"

#include <QCoreApplication>
#include <QQmlEngine>
#include <QWindow>

class SessionLockGrant {};
class SessionLockShell {};

SessionLock *SessionLock::instance()
{
    static SessionLock *lock = new SessionLock(QCoreApplication::instance());
    return lock;
}

SessionLock *SessionLock::create(QQmlEngine *, QJSEngine *)
{
    QQmlEngine::setObjectOwnership(instance(), QQmlEngine::CppOwnership);
    return instance();
}

SessionLock::SessionLock(QObject *parent) : QObject(parent) {}

SessionLock::~SessionLock() = default;

bool SessionLock::allowed() const
{
    return true;
}

void SessionLock::lock()
{
    if (m_stage != Stage::Unlocked)
        return;
    setStage(Stage::Locking);
    QMetaObject::invokeMethod(this, &SessionLock::granted, Qt::QueuedConnection);
}

void SessionLock::unlock()
{
    if (m_stage != Stage::Locked)
        return;
    setStage(Stage::Unlocked);
}

bool SessionLock::placeOnLock(QWindow *)
{
    return m_stage != Stage::Unlocked;
}

void SessionLock::granted()
{
    if (m_stage == Stage::Locking)
        setStage(Stage::Locked);
}

void SessionLock::ended()
{
    setStage(Stage::Unlocked);
}

void SessionLock::setStage(Stage stage)
{
    if (stage == m_stage)
        return;
    m_stage = stage;
    Q_EMIT stageChanged();
}
