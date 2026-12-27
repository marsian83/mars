pragma ComponentBehavior: Bound
import QtQuick

SegmentedRow {
    id: row

    required property var idle

    objectName: "lock.notifications"
    choices: [{ key: "none", name: "Nothing" }, { key: "count", name: "How Many" }, { key: "apps", name: "Which Apps" }]
    chosen: idle.lock_screen?.notifications ?? "none"
}
