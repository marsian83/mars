pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property SettingsPage page
    required property Topic windows
    readonly property var shake: windows.data.shake ?? ({})

    title: "Shake pointer to find it"
    sub: shake.installed || !windows.ready ? "" : "The mars-shake plugin isn't loaded in Hyprland."
    titleTrail: Component {
        InfoMark {
            heading: "Shake pointer to find it"
            text: "Lost the pointer? Shake the mouse or swipe back and forth on the touchpad, and it grows for a moment."
            demo: Component { ShortcutDemo { binding: ({ combos: [], demo: "shake" }); inputs: false } }
        }
    }
    enabled: !!shake.installed
    trail: Component {
        Switch {
            checked: !!row.shake.on
            act: (on, done) => row.page.run("windows.set", { shake: on }, done)
        }
    }
}
