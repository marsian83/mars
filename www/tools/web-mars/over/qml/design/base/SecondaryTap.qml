import QtQuick

TapHandler {
    id: click

    property bool holds: true
    property TapHandler hold: null
    signal asked(real x, real y)

    gesturePolicy: TapHandler.ReleaseWithinBounds
    acceptedButtons: Qt.RightButton
    acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
    onTapped: (point, button) => asked(point.position.x, point.position.y)

    readonly property Component holdMaker: Component {
        TapHandler {
            enabled: click.enabled && click.holds
            acceptedDevices: PointerDevice.TouchScreen
            onLongPressed: click.asked(point.position.x, point.position.y)
        }
    }

    function placeHold(): void {
        if (hold)
            hold.destroy()
        hold = parent ? holdMaker.createObject(parent) : null
    }

    onParentChanged: placeHold()
    Component.onCompleted: placeHold()
}
