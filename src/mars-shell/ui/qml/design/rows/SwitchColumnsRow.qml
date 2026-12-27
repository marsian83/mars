pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property var columns
    required property var values
    required property var act
    property bool switchable: true

    trail: Component {
        Row {
            Repeater {
                model: row.columns
                Item {
                    id: cell
                    required property var modelData
                    width: Tokens.switchColumn
                    height: cellSwitch.height
                    Switch {
                        id: cellSwitch
                        objectName: `${row.objectName}.${cell.modelData.key}`
                        anchors.horizontalCenter: parent.horizontalCenter
                        enabled: row.switchable
                        Accessible.name: `${row.title}, ${cell.modelData.title}`
                        checked: !!row.values[cell.modelData.key]
                        act: (on, done) => row.act(cell.modelData.key, on, done)
                    }
                }
            }
        }
    }
}
