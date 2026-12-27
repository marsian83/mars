pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: switches

    required property SettingsPage page
    required property var choices
    required property bool hasBattery

    width: parent ? parent.width : implicitWidth

    component ChoiceSwitch: SwitchRow {
        focusable: true
        values: switches.choices
        act: (change, done) => switches.page.run("gamemode.set", change, done)
    }

    Header { text: "While you play any game" }
    SettingsGroup {
        ChoiceSwitch {
            key: "hold_notifications"
            title: "Quiet notifications while you play"
            sub: "You’ll find them in Notifications later"
        }
        ChoiceSwitch {
            key: "mute_clicks"
            title: "Mute key and click sounds"
        }
        ChoiceSwitch {
            key: "keep_awake"
            title: "Keep the screen awake"
            sub: "Also when you play with a controller"
        }
        ChoiceSwitch {
            visible: switches.hasBattery
            key: "performance_on_battery"
            title: "Full speed on battery"
            sub: "Smoother games, but the battery drains faster"
        }
    }
}
