pragma ComponentBehavior: Bound
import QtQuick

SettingsGroup {
    id: group

    property var keys: []
    property Component delegate: null

    visible: keys.length > 0
    onKeysChanged: Qt.callLater(follow)
    Component.onCompleted: follow()

    function follow(): void {
        order.follow(keys)
    }

    KeyOrder { id: order }
    Repeater {
        model: order
        delegate: group.delegate
    }
}
