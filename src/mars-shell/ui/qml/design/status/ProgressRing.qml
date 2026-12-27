pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: ring

    property real progress: -1
    property bool finished: false
    property bool ticks: false
    property real line: Tokens.progressRingLine
    readonly property bool carrying: progress >= 0
    readonly property real landedAt: 0.97
    readonly property bool landed: ticks && finished && fill.value >= landedAt
    readonly property real tickFrom: 0.7

    implicitWidth: Tokens.barRing
    implicitHeight: Tokens.barRing

    onCarryingChanged: if (carrying) fill.jump(Tokens.unit(progress))

    Spring { id: fill; essential: true; feel: Feels.glide; target: ring.carrying && !ring.finished ? Tokens.unit(ring.progress) : 1 }
    Spring { id: drawn; feel: Feels.fade; target: ring.carrying && !ring.landed ? 1 : 0 }
    Spring { id: ticked; feel: Tokens.springy(Feels.snap); target: ring.landed ? 1 : 0 }

    Item {
        anchors.fill: parent
        opacity: Tokens.unit(drawn.value)
        visible: opacity > 0

        Arc {
            anchors.fill: parent
            color: Theme.alpha(Theme.fg, Tokens.trackAlpha)
            line: ring.line
            sweep: 1
        }
        Arc {
            anchors.fill: parent
            rotation: -90
            color: Theme.accent
            line: ring.line
            sweep: Tokens.unit(fill.value)
        }
    }

    VoiceCheck {
        anchors.centerIn: parent
        width: ring.width
        height: ring.height
        visible: ring.ticks && ticked.value > 0.01
        ink: Theme.accent
        progress: Tokens.unit(ticked.value)
        scale: ring.tickFrom + (1 - ring.tickFrom) * ticked.value
    }
}
