pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property RowAccordion accordion
    required property string key
    property list<string> changed

    clickable: true
    expanded: accordion.opened === key
    sub: Format.capitalised(changed.filter(words => words !== "").join(", "))
    onClicked: accordion.toggle(row, key)
}
