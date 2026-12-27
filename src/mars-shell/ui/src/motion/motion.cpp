#include "motion.h"

#include <QCoreApplication>
#include <QJSEngine>

Motion *Motion::instance()
{
    static Motion *motion = new Motion(QCoreApplication::instance());
    return motion;
}

Motion *Motion::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(instance(), QJSEngine::CppOwnership);
    return instance();
}

void Motion::setReduced(bool reduced)
{
    if (reduced == s_reduced)
        return;
    s_reduced = reduced;
    Q_EMIT reducedChanged();
}
