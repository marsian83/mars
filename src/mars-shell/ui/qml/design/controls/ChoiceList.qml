pragma ComponentBehavior: Bound
import QtQuick

RowGroup {
    id: list

    property var choices: []
    property string chosen
    signal picked(string key)

    returnsToSelected: true
    implicitWidth: rows.implicitWidth
    implicitHeight: rows.implicitHeight

    Column {
        id: rows
        width: list.width
        Repeater {
            model: list.choices
            ListRow {
                id: row
                required property var modelData
                objectName: "choice." + modelData.key
                Accessible.name: modelData.name
                padX: Tokens.pad
                selected: modelData.key === list.chosen
                onClicked: if (!row.selected) list.picked(row.modelData.key)
                Txt {
                    role: row.selected ? "strong" : ""
                    text: row.modelData.name
                }
            }
        }
    }
}
