#include "theme.h"

#include <QtCore/QEvent>
#include <QtCore/QFileInfo>
#include <QtCore/QVariant>
#include <QtGui/QGuiApplication>
#include <QtGui/QIcon>
#include <QtGui/QPixmap>
#include <qpa/qwindowsysteminterface.h>

namespace mars {

using namespace Qt::StringLiterals;

Theme::Theme(std::unique_ptr<QPlatformTheme> portal)
    : m_portal(std::move(portal))
    , m_file([this] { fileChanged(); })
    , m_look(parseLook(m_file.content()))
    , m_tooltipsThemed(m_look && m_look->palette)
{
}

void Theme::fileChanged()
{
    const bool wasThemed = m_look.has_value();
    m_look = parseLook(m_file.content());
    if (!wasThemed && !m_look)
        return;
    m_tooltipsThemed = m_tooltipsThemed || (m_look && m_look->palette);

    QWindowSystemInterface::handleThemeChange<QWindowSystemInterface::SynchronousDelivery>();
    // Qt's theme change leaves open widgets in the font they had.
    QEvent fontChange(QEvent::ApplicationFontChange);
    QCoreApplication::sendEvent(qGuiApp, &fontChange);
}

const QPalette *Theme::palette(Palette type) const
{
    if (m_look && m_look->palette && (type == SystemPalette || type == ToolTipPalette))
        return &*m_look->palette;
    // Tooltips keep the last palette they were given, so they need the stock one back.
    if (type == ToolTipPalette && m_tooltipsThemed)
        return m_portal->palette(SystemPalette);
    return m_portal->palette(type);
}

const QFont *Theme::font(Font type) const
{
    if (!m_look)
        return m_portal->font(type);
    switch (type) {
    case SystemFont:
        return &m_look->text;
    case FixedFont:
        return &m_look->code;
    default:
        return nullptr;
    }
}

QVariant Theme::themeHint(ThemeHint hint) const
{
    if (m_look && m_look->palette && hint == StyleNames)
        return QStringList{u"Fusion"_s};
    return m_portal->themeHint(hint);
}

Qt::ColorScheme Theme::colorScheme() const
{
    return m_portal->colorScheme();
}

Qt::ContrastPreference Theme::contrastPreference() const
{
    return m_portal->contrastPreference();
}

Qt::MotionPreference Theme::motionPreference() const
{
    return m_portal->motionPreference();
}

void Theme::requestColorScheme(Qt::ColorScheme scheme)
{
    m_portal->requestColorScheme(scheme);
}

QPlatformMenuItem *Theme::createPlatformMenuItem() const
{
    return m_portal->createPlatformMenuItem();
}

QPlatformMenu *Theme::createPlatformMenu() const
{
    return m_portal->createPlatformMenu();
}

QPlatformMenuBar *Theme::createPlatformMenuBar() const
{
    return m_portal->createPlatformMenuBar();
}

void Theme::showPlatformMenuBar()
{
    m_portal->showPlatformMenuBar();
}

QPlatformSystemTrayIcon *Theme::createPlatformSystemTrayIcon() const
{
    return m_portal->createPlatformSystemTrayIcon();
}

bool Theme::usePlatformNativeDialog(DialogType type) const
{
    return m_portal->usePlatformNativeDialog(type);
}

QPlatformDialogHelper *Theme::createPlatformDialogHelper(DialogType type) const
{
    return m_portal->createPlatformDialogHelper(type);
}

QPixmap Theme::standardPixmap(StandardPixmap pixmap, const QSizeF &size) const
{
    return m_portal->standardPixmap(pixmap, size);
}

QIcon Theme::fileIcon(const QFileInfo &file, IconOptions options) const
{
    return m_portal->fileIcon(file, options);
}

QIconEngine *Theme::createIconEngine(const QString &name) const
{
    return m_portal->createIconEngine(name);
}

QList<QKeySequence> Theme::keyBindings(QKeySequence::StandardKey key) const
{
    return m_portal->keyBindings(key);
}

QString Theme::standardButtonText(int button) const
{
    return m_portal->standardButtonText(button);
}

QKeySequence Theme::standardButtonShortcut(int button) const
{
    return m_portal->standardButtonShortcut(button);
}

}
