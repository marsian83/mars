#pragma once

#include "look.h"
#include "theme_file.h"

#include <qpa/qplatformtheme.h>

#include <memory>

namespace mars {

class Theme final : public QPlatformTheme
{
public:
    explicit Theme(std::unique_ptr<QPlatformTheme> portal);

    const QPalette *palette(Palette type) const override;
    const QFont *font(Font type) const override;
    QVariant themeHint(ThemeHint hint) const override;

    Qt::ColorScheme colorScheme() const override;
    Qt::ContrastPreference contrastPreference() const override;
    Qt::MotionPreference motionPreference() const override;
    void requestColorScheme(Qt::ColorScheme scheme) override;

    QPlatformMenuItem *createPlatformMenuItem() const override;
    QPlatformMenu *createPlatformMenu() const override;
    QPlatformMenuBar *createPlatformMenuBar() const override;
    void showPlatformMenuBar() override;
    QPlatformSystemTrayIcon *createPlatformSystemTrayIcon() const override;
    bool usePlatformNativeDialog(DialogType type) const override;
    QPlatformDialogHelper *createPlatformDialogHelper(DialogType type) const override;

    QPixmap standardPixmap(StandardPixmap pixmap, const QSizeF &size) const override;
    QIcon fileIcon(const QFileInfo &file, IconOptions options) const override;
    QIconEngine *createIconEngine(const QString &name) const override;
    QList<QKeySequence> keyBindings(QKeySequence::StandardKey key) const override;
    QString standardButtonText(int button) const override;
    QKeySequence standardButtonShortcut(int button) const override;

private:
    void fileChanged();

    std::unique_ptr<QPlatformTheme> m_portal;
    ThemeFile m_file;
    std::optional<Look> m_look;
    bool m_tooltipsThemed = false;
};

}
