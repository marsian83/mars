pragma ComponentBehavior: Bound
import QtQuick

UnfoldingRow {
    id: row

    required property SettingsPage page
    required property Menu menu
    readonly property var input: inputTopic.data
    readonly property bool hasMouse: input.has_mouse === true
    readonly property int repeatDelay: input.repeat_delay ?? KeyboardWords.usualRepeatDelay

    key: "typing"
    title: "Easier typing and clicking"
    holds: ["Delay until repeat", "Click with"]
    changed: [repeatDelay === KeyboardWords.usualRepeatDelay ? "" : `keys repeat after ${repeatDelay} ms`, hasMouse && input.left_handed ? "right button clicks" : ""]

    Topic { id: inputTopic; name: "input" }

    detail: Component {
        Column {
            RepeatDelayRow {
                nested: true
                sub: "How long to hold a key before it repeats"
                page: row.page
                input: row.input
            }
            MainButtonRow {
                nested: true
                visible: row.hasMouse
                sub: `The ${row.input.left_handed ? "left" : "right"} mouse button opens menus`
                page: row.page
                input: row.input
                pickMenu: row.menu
            }
        }
    }
}
