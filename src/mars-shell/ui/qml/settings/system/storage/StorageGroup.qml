pragma ComponentBehavior: Bound
import QtQuick

SettingsGroup {
    id: group

    property var keys: []
    property Component delegate: null
    readonly property bool pointed: pointer.hovered

    visible: keys.length > 0
    onKeysChanged: follow()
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

    HoverHandler { id: pointer }
    KeyOrder { id: order }
    Repeater {
        id: rows
        model: order
        delegate: group.delegate
    }
}
