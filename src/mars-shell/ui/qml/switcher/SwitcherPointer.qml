pragma ComponentBehavior: Bound
import QtQuick

MouseArea {
    id: pointer

    required property SwitcherDesign design
    required property string selected
    property var restedAt: null
    signal pointed(string address)
    signal picked(string address)
    signal dismissed()

    hoverEnabled: true
    acceptedButtons: Qt.AllButtons

    function moved(x: real, y: real): bool {
        if (!restedAt) {
            restedAt = Qt.point(x, y)
            return false
        }
        if (Math.hypot(x - restedAt.x, y - restedAt.y) < Tokens.switcherPointerPx)
            return false
        restedAt = Qt.point(x, y)
        return true
    }

    onPositionChanged: mouse => {
        if (!design || !moved(mouse.x, mouse.y))
            return
        design.pointerAt(mouse.x, mouse.y)
        const address = design.followsPointer ? design.addressAt(mouse.x, mouse.y) : ""
        if (address !== "" && address !== selected)
            pointed(address)
    }
    onClicked: mouse => {
        const address = design?.addressAt(mouse.x, mouse.y) ?? ""
        if (address === "")
            dismissed()
        else if (mouse.button === Qt.LeftButton)
            picked(address)
    }
    onDesignChanged: restedAt = null
}
