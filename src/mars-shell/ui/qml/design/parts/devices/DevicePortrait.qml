pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: portrait

    property var screen: null
    property string mark: ""
    readonly property real fill: 0.72
    readonly property real popFrom: 0.6
    readonly property real room: Math.min(width, height) * fill
    readonly property bool done: mark === "done"
    readonly property bool refused: mark === "declined" || mark === "failed"

    Concentric.minimum: Tokens.control
    color: Theme.alpha(Theme.fg, Tokens.fill)

    onMarkChanged: {
        if (done || refused) {
            pop.jump(popFrom)
            pop.target = 1
        }
    }

    DeviceOutline {
        anchors.centerIn: parent
        width: portrait.room
        height: portrait.room
        screen: portrait.screen
        opacity: portrait.mark === "declined" ? Tokens.disabledAlpha : 1
    }
    Spinner {
        anchors.centerIn: parent
        spinning: portrait.mark === "busy"
        visible: spinning
    }
    Badge {
        anchors.centerIn: parent
        visible: portrait.done || portrait.refused
        tone: portrait.refused ? "danger" : portrait.done ? "on" : ""
        glyph: portrait.done ? Tokens.glyphCheck : portrait.mark === "failed" ? Tokens.glyphExclamation : Tokens.glyphClose
        scale: pop.value
    }
    Spring { id: pop; feel: Feels.pop; target: 1 }
}
