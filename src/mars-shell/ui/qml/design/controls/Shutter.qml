pragma ComponentBehavior: Bound
import QtQuick

Nudge {
    id: shutter

    property bool video: false
    property bool recording: false
    property bool ready: true
    property string tip
    signal clicked()

    readonly property real restAlpha: 0.92
    readonly property real hoverShade: 1.1
    readonly property color ink: Qt.rgba(1, 1, 1, restAlpha)
    readonly property bool lit: ready && hover.hovered
    readonly property color mark: video ? (lit ? Theme.shade(Theme.red, hoverShade) : Theme.red) : lit ? "white" : ink
    readonly property real disc: Tokens.shutter - 2 * (Tokens.shutterRing + Tokens.shutterGap)
    readonly property real stopped: stopping.value

    pressed: ready && tap.pressed
    opacity: ready ? 1 : Tokens.disabledAlpha
    implicitWidth: Tokens.shutter
    implicitHeight: Tokens.shutter

    Spring { id: stopping; essential: true; feel: Feels.snap; target: shutter.recording ? 1 : 0 }

    RoundedBox {
        anchors.fill: parent
        radius: width / 2
        color: "transparent"
        border.width: Tokens.shutterRing
        border.color: shutter.ink
    }
    RoundedBox {
        anchors.centerIn: parent
        width: shutter.disc
        height: shutter.disc
        radius: width / 2
        color: shutter.mark
        opacity: Tokens.unit(1 - shutter.stopped)
        scale: 1 - (1 - Tokens.shutterStopFrom) * shutter.stopped
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
    RoundedBox {
        anchors.centerIn: parent
        width: Tokens.shutterStop
        height: Tokens.shutterStop
        radius: Tokens.small
        color: shutter.mark
        opacity: Tokens.unit(shutter.stopped)
        scale: Tokens.shutterStopFrom + (1 - Tokens.shutterStopFrom) * shutter.stopped
    }
    TipHover {
        id: hover
        parent: shutter.hits
        text: shutter.tip
        cursorShape: Qt.PointingHandCursor
    }
    TapHandler {
        id: tap
        parent: shutter.hits
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: if (shutter.ready) shutter.clicked()
    }
}
