pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: tile

    required property string text
    property string glyph
    property Item frame: parent
    property bool lifted: false
    property bool faded: false
    property bool inert: false
    property bool pops: false
    readonly property real arrival: pops && !Tokens.reducedMotion ? Tokens.chipSmallest + (1 - Tokens.chipSmallest) * Math.max(0, pop.value) : 1
    readonly property bool hovered: hand.containsMouse
    readonly property bool dragging: hand.pressed

    signal grabbed(point at, point origin)
    signal dragged(point at)
    signal dropped()
    signal activated()
    signal popped()

    implicitWidth: look.implicitWidth
    implicitHeight: look.implicitHeight
    opacity: faded ? Tokens.disabledAlpha : 1
    activeFocusOnTab: !inert
    Accessible.role: Accessible.Button
    Accessible.name: text
    Keys.onReturnPressed: tile.activated()
    Keys.onEnterPressed: tile.activated()
    Keys.onSpacePressed: tile.activated()

    Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }

    Spring { id: lift; feel: Feels.press; target: tile.lifted ? 1 : 0 }
    Spring {
        id: pop
        essential: true
        feel: Tokens.springy(Feels.arrive)
        Component.onCompleted: if (tile.pops) target = 1
        onSettled: if (tile.pops) tile.popped()
    }

    Item {
        anchors.fill: parent
        scale: (1 + Tokens.chipLift * lift.value) * tile.arrival
        opacity: tile.pops ? Math.min(1, pop.value * 2) : 1

        Shadow {
            card: look
            radius: look.radius
            layers: Tokens.shadowLifted
            room: Tokens.shadowLiftedRoom
            opacity: lift.value
            visible: opacity > 0.01
        }
        Chip {
            id: look
            anchors.fill: parent
            glyph: tile.glyph
            text: tile.text
            color: tile.lifted ? Theme.mix(Theme.bg, Theme.fg, Tokens.hover)
                 : Theme.alpha(Theme.fg, tile.hovered ? Tokens.selected : Tokens.fill)
            Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        }
        FocusRing {
            visible: tile.activeFocus
            around: look
            cornerRadius: look.radius
        }
    }

    MouseArea {
        id: hand
        anchors.fill: parent
        enabled: !tile.inert
        hoverEnabled: true
        preventStealing: true
        cursorShape: tile.lifted ? Qt.ClosedHandCursor : Qt.OpenHandCursor
        onPressed: mouse => {
            tile.forceActiveFocus()
            tile.grabbed(hand.mapToItem(tile.frame, mouse.x, mouse.y), tile.mapToItem(tile.frame, 0, 0))
        }
        onPositionChanged: mouse => {
            if (pressed)
                tile.dragged(hand.mapToItem(tile.frame, mouse.x, mouse.y))
        }
        onReleased: tile.dropped()
        onCanceled: tile.dropped()
    }
}
