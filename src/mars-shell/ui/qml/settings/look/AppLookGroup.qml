pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: group

    required property SettingsPage host
    readonly property var iconColors: [{ key: "original", name: "Original" }, { key: "tinted", name: "Tinted" }]

    width: parent ? parent.width : implicitWidth
    visible: appsTopic.ready

    HeldPick { id: iconColor; inEffect: appsTopic.data.icon_color ?? "original" }
    Topic { id: appsTopic; name: "apps" }
    Header { text: "Apps" }
    SettingsGroup {
        SettingsRow {
            title: "Theme apps"
            sub: "Use the theme's colours in other apps"
            trail: Component {
                Switch {
                    objectName: "settings.theme.apps"
                    checked: !!appsTopic.data.theme_apps
                    act: (on, done) => group.host.run("apps.theme_apps", { on: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Icon colour"
            sub: "Tinted app icons match the theme, downloaded from GitHub"
            trail: Component {
                Segmented {
                    objectName: "settings.theme.icon_color"
                    choices: group.iconColors
                    chosen: iconColor.shown
                    onPicked: key => iconColor.choose(key, (color, done) => group.host.run("apps.icon_color", { color: color }, done))
                }
            }
        }
    }
}
