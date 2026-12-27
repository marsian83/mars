pragma ComponentBehavior: Bound
import QtQuick

SettingsGroup {
    id: group

    property var keys: []
    property Component delegate: null

    visible: keys.length > 0
    onKeysChanged: Qt.callLater(follow)
    Component.onCompleted: follow()

    function rowOf(key: string): Item {
        for (let i = 0; i < rows.count; ++i) {
            const row = rows.itemAt(i)
            if (row && row.key === key)
                return row
        }
        return null
    }
    function follow(): void {
        order.follow(keys)
    }

    KeyOrder { id: order }
    Repeater {
        id: rows
        model: order
        delegate: group.delegate
    }
}
