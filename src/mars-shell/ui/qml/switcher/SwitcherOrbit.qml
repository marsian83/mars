pragma ComponentBehavior: Bound
import QtQuick

SwitcherDesign {
    id: orbit

    property string hovered: ""
    readonly property int count: switcher.windows.count
    readonly property point middle: Qt.point(width / 2, height * Tokens.switcherOrbitMiddle)
    readonly property size radii: Qt.size(width * Tokens.switcherOrbitShare.width, height * Tokens.switcherOrbitShare.height)
    readonly property real wayRound: 2 * Math.PI * Math.sqrt((radii.width * radii.width + radii.height * radii.height) / 2)
    readonly property real moonWidth: Math.min(width * Tokens.switcherMoonShare.width, wayRound / Math.max(count - 1, 1) * Tokens.switcherMoonsFull)

    followsPointer: false

    function addressAt(x: real, y: real): string {
        let found = ""
        for (let i = 0; i < flying.count; ++i) {
            const one = flying.itemAt(i) as OrbitedWindow
            if (within(one, x, y) && (found === "" || one.picked))
                found = one.window.address
        }
        return found
    }

    function pointerAt(x: real, y: real): void {
        hovered = addressAt(x, y)
    }

    OrbitRing {
        x: orbit.middle.x - width / 2
        y: orbit.middle.y - height / 2
        width: 2 * orbit.radii.width
        height: 2 * orbit.radii.height
        visible: orbit.count > 1
    }
    Item {
        x: orbit.middle.x
        y: orbit.middle.y

        Repeater {
            id: flying
            model: orbit.switcher.windows

            OrbitedWindow {
                required property var model
                required property int index
                capture: orbit.switcher.capture
                window: model
                still: orbit.switcher.stillOf(index)
                place: index
                stepsAhead: orbit.switcher.pickedAt < 0 ? index + 1 : (index - orbit.switcher.pickedAt + orbit.count) % Math.max(orbit.count, 1)
                count: orbit.count
                radii: orbit.radii
                centreRoom: Qt.size(orbit.width * Tokens.switcherCentreShare.width, orbit.height * Tokens.switcherCentreShare.height)
                moonRoom: Qt.size(orbit.moonWidth, orbit.height * Tokens.switcherMoonShare.height)
                hovered: orbit.hovered === model.address
            }
        }
    }
    WindowTitle {
        anchors.horizontalCenter: parent.horizontalCenter
        y: orbit.height * Tokens.switcherOrbitTitle
        role: "headline"
        iconSize: Tokens.switcherTitleIcon
        most: orbit.radii.width
        window: orbit.pickedWindow
    }
}
