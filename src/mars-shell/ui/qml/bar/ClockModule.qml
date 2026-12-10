pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: clock

    property bool iconShown: true
    readonly property real inset: Tokens.barTextInset

    width: clockLine.implicitWidth + 2 * inset
    height: Tokens.barModuleHeight

    Tint {
        anchors.fill: parent
        Concentric.minimum: Tokens.smallCorner(height)
        level: clockMouse.containsMouse ? Tokens.hoverBare : 0
    }
    ClockLine {
        id: clockLine
        x: clock.inset
        height: parent.height
        timeHidden: Shell.shown.indexOf("lockveil") >= 0
    }
    MouseArea {
        id: clockMouse
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        cursorShape: Qt.PointingHandCursor
        onReleased: if (containsMouse) Shell.dispatch("toggle", "calendar")
    }
}
