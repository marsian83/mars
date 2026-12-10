# mars-qt-theme

Qt 6 apps in the Mars look: the Fusion style, the theme's palette, its text and coding fonts,
live. A Qt platform theme plugin (`$MARS_PREFIX/lib/mars/qt6/plugins/platformthemes`, found
through `QT_PLUGIN_PATH` in `uwsm/env`), built by `setup.sh` (`make install PREFIX=...`) and
packaged as mars-qt-theme.

- `theme/templates/qt.json` is the look; mars-theme renders it to `~/.config/mars/theme/qt.json`.
  Its colours are `QPalette` role names by group: `all`, then what `inactive` and `disabled`
  change. A name Qt doesn't know or a bad colour makes the whole file unparsable.
- **Without colours only the fonts are ours**: that is how mars-theme writes the file with
  Settings > Apps > Theme apps off, so the switch leaves text alone.
- **Missing, empty or unparsable means unthemed**: the plugin then answers exactly as Qt's
  portal theme.
- Everything else (the open and save dialogs, dark or light, tray icons) goes to Qt's own portal
  theme, which the plugin wraps.

## How it loads, and what happens when it can't

`QT_QPA_PLATFORMTHEME` takes one name, not a list, in Qt 5 and 6: a name of our own would leave
an app that can't load the plugin without the file picker. So the variable stays
`xdgdesktopportal` and the plugin claims that name. `QT_PLUGIN_PATH` is searched before Qt's
folder and the first of two equal claims wins. The plugin makes the stock theme by its other
name, `flatpak`, which it must never claim itself: that would be an endless loop.

- Plugin absent, or the app is Qt 5: Qt finds only its stock portal theme.
- Qt of another minor version: Qt skips the plugin, as it does any QPA plugin.
- Qt of another patch version (an update before the next `setup.sh`, an app with its own Qt):
  the plugin hands over the stock theme untouched.

mars-ui leaves `QT_PLUGIN_PATH` out (`setQtEnvironment` in its `main.cpp`).

KDE Frameworks apps get the fonts but keep Breeze's colours: their KColorSchemeManager sets
their palette itself.
