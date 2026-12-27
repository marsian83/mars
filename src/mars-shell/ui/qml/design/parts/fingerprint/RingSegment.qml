pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: segment

    required property int index
    required property real size
    required property real line
    required property real degrees
    required property real gap
    property bool lit: false
    property real litAlpha: 1
    readonly property real sweepDegrees: degrees - gap
    readonly property real middle: (sweepDegrees / 2) * Math.PI / 180
    readonly property real radius: size / 2 - line / 2

    function settle(): void {
        shine.jump(lit ? 1 : 0)
        grow.jump(lit ? 1 : Tokens.ringSegmentFrom)
    }

    width: size
    height: size
    rotation: index * degrees - 90 + gap / 2

    onLitChanged: {
        grow.jump(Tokens.ringSegmentFrom)
        if (!lit) {
            shine.jump(0)
            return
        }
        grow.target = 1
        shine.target = 1
    }
    Component.onCompleted: settle()

    Spring { id: shine; feel: Feels.fade }
    Spring { id: grow; feel: Feels.pop }

    Arc {
        anchors.fill: parent
        color: Theme.alpha(Theme.fg, Tokens.trackAlpha)
        line: segment.line
        sweep: segment.sweepDegrees / 360
    }
    Arc {
        anchors.fill: parent
        color: Theme.accent
        line: segment.line
        sweep: segment.sweepDegrees / 360
        opacity: shine.value * segment.litAlpha
        visible: opacity > 0
        transform: Scale {
            origin.x: segment.size / 2 + segment.radius * Math.cos(segment.middle)
            origin.y: segment.size / 2 + segment.radius * Math.sin(segment.middle)
            xScale: grow.value
            yScale: grow.value
        }
    }
}
