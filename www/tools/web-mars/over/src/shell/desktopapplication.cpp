#include "desktopapplication.h"

#include <QCoreApplication>
#include <QQmlEngine>

DesktopApplication *DesktopApplication::instance()
{
    static DesktopApplication *app = new DesktopApplication(QCoreApplication::instance());
    return app;
}

DesktopApplication *DesktopApplication::create(QQmlEngine *, QJSEngine *)
{
    QQmlEngine::setObjectOwnership(instance(), QQmlEngine::CppOwnership);
    return instance();
}

void DesktopApplication::serve(const QString &) {}

void DesktopApplication::activate(const QVariantMap &)
{
    Q_EMIT activated(QString());
}

void DesktopApplication::activateAction(const QString &action, const QVariantList &parameter,
                                        const QVariantMap &)
{
    Q_EMIT actionActivated(action, parameter.isEmpty() ? QString() : parameter.first().toString());
}

int raiseRunningInstance(int &, char **, const QString &)
{
    return 0;
}
