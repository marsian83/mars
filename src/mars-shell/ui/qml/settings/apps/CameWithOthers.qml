pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property var apps
    required property RowAccordion accordion
    readonly property string key: "with_others"

    objectName: "apps.with_others"
    title: "Came with other apps"
    sub: "Tools you didn’t install yourself"
    value: Format.number(apps.length)
    valueNum: true
    clickable: true
    expanded: accordion.opened === key
    onClicked: accordion.toggle(row, key)
    detail: Component {
        NameList { names: row.apps.map(app => app.name) }
    }
}
