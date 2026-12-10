#include "installerlook.h"

#include <QCoreApplication>
#include <QJSEngine>

#include "core/client.h"

using namespace Qt::StringLiterals;

namespace {

QVariantMap shippedCorners()
{
    QVariantMap corners;
    for (const QString &entry : QStringLiteral(MARS_INSTALLER_CORNERS).split(u',')) {
        const QString name = entry.section(u'=', 0, 0);
        const QString pixels = entry.section(u'=', 1, 1);
        corners.insert(name, pixels.toInt());
    }
    return corners;
}

}

InstallerLook *InstallerLook::instance()
{
    static InstallerLook *look = new InstallerLook(QCoreApplication::instance());
    return look;
}

InstallerLook *InstallerLook::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(instance(), QJSEngine::CppOwnership);
    return instance();
}

InstallerLook::InstallerLook(QObject *parent) : QObject(parent) {}

void InstallerLook::seed()
{
    m_theme = CoreClient::instance()->acquire(u"theme"_s);
    m_corners = CoreClient::instance()->acquire(u"corners"_s);
    fill(m_corners, shippedCorners());
}

void InstallerLook::show(const QVariantMap &colors, bool dark)
{
    fill(m_theme, {{u"colors"_s, colors}, {u"dark"_s, dark}});
}

void InstallerLook::fill(TopicData *topic, const QVariantMap &state)
{
    if (!topic || (topic->ready && topic->state == state))
        return;
    topic->state = state;
    topic->ready = true;
    Q_EMIT topic->changed();
}
