import QtQuick

QtObject {
    property string output: ""
    readonly property bool known: true
    readonly property var screen: Qt.application.screens[0]
    readonly property size size: screen ? Qt.size(screen.width * screen.devicePixelRatio, screen.height * screen.devicePixelRatio) : Qt.size(0, 0)
}
