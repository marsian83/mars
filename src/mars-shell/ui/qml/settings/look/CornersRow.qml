pragma ComponentBehavior: Bound
import QtQuick

SettingsGroup {
    id: corners

    required property var run

    readonly property var levels: [
        { key: "sharp", name: "Sharp" },
        { key: "default", name: "Default" },
        { key: "rounder", name: "Rounder" }
    ]
    readonly property var subs: ({
        sharp: "Square windows and panels. Buttons and fields keep a slight curve.",
        default: "Windows, panels and controls rounded to match.",
        rounder: "Rounder windows and panels, softer controls."
    })
    readonly property HeldPick pick: HeldPick { inEffect: Tokens.corners.level ?? "default" }

    SettingsRow {
        title: "Corners"
        sub: corners.subs[corners.pick.shown] ?? ""
        trail: Component {
            Segmented {
                objectName: "settings.corners"
                choices: corners.levels
                chosen: corners.pick.shown
                onPicked: key => corners.pick.choose(key, (level, done) => corners.run("corners.level", { level: level }, done))
            }
        }
    }
    SettingsRow {
        nested: true
        visible: corners.pick.shown === "sharp"
        title: "Square corners on websites"
        sub: "Pages in the browser lose their rounded corners too, avatars and switches included."
        trail: Component {
            Switch {
                objectName: "settings.corners.websites"
                checked: Tokens.corners.websites ?? false
                act: (on, done) => corners.run("corners.websites", { websites: on }, done)
            }
        }
    }
}
