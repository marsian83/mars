#include "theme.h"

#include <QtCore/QtGlobal>
#include <qpa/qplatformthemefactory_p.h>
#include <qpa/qplatformthemeplugin.h>

using namespace Qt::StringLiterals;

class MarsThemePlugin : public QPlatformThemePlugin
{
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QPlatformThemeFactoryInterface_iid FILE "plugin.json")

public:
    QPlatformTheme *create(const QString &, const QStringList &) override
    {
        // The stock portal plugin's other name. Its own, "xdgdesktopportal", is ours (plugin.json)
        // and would lead back here.
        std::unique_ptr<QPlatformTheme> portal(QPlatformThemeFactory::create(u"flatpak"_s));
        const bool builtForThisQt = qstrcmp(qVersion(), QT_VERSION_STR) == 0;
        if (!portal || !builtForThisQt)
            return portal.release();
        return new mars::Theme(std::move(portal));
    }
};

#include "plugin.moc"
