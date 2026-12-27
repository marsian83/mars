pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: choices

    readonly property int hour: 3600
    signal chosen(string app, var change)
    signal settingsAsked()

    function headingFor(note: var): string {
        return `Quiet ${note.app} for`
    }
    function rowsFor(note: var): var {
        const app = note.key
        const quiet = more => () => choices.chosen(app, Object.assign({ level: "quiet" }, more))
        return [
            ["1 Hour", quiet({ for_s: hour })],
            ["8 Hours", quiet({ for_s: 8 * hour })],
            ["Always", quiet({})],
            null,
            ["Turn Off Notifications", () => choices.chosen(app, { level: "off" })],
            ["Notification Settings", () => choices.settingsAsked()]
        ]
    }
}
