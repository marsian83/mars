#include "launch.h"

#include <QJSEngine>
#include <QWindow>

#include "corehandle.h"
#include "webdesktop.h"

void activateWindow(QWindow *, const QString &) {}

Launch *Launch::create(QQmlEngine *, QJSEngine *engine)
{
    return new Launch(engine);
}

Launch::Launch(QJSEngine *engine) : QObject(engine), m_engine(engine) {}

void Launch::call(const QString &verb, const QVariantMap &args, const QJSValue &onReply)
{
    CoreClient::instance()->call(verb, args, scriptReply(m_engine, onReply));
}
