import QtQuick

Item {
    property real sceneWidth
    property real sceneHeight
    property rect framed
    property string caption
    property bool comparing
    property string before
    property string after
    property Item savedScene
    default property alias scene: screen.data
    readonly property bool mapped: visible && Window.window !== null && Window.window.visible

    Item {
        id: screen
    }
}
