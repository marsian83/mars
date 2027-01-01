pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: check

    property bool chosen: false
    property bool partly: false
    property bool springs: true
    readonly property real natural: 18
    readonly property real side: Math.min(width, height)
    readonly property real ringWidth: 1.5
    readonly property real ringAlpha: 0.45
    readonly property real overgrow: 1.15
    readonly property real tickWidth: 2
    readonly property real unseen: 0.001
    readonly property real lightAccentFrom: 0.6
    readonly property color markColor: Theme.accent.hslLightness > lightAccentFrom ? "black" : "white"
    readonly property list<point> tickPoints: [Qt.point(0.28, 0.52), Qt.point(0.44, 0.67), Qt.point(0.73, 0.36)]
    readonly property list<point> dashPoints: [Qt.point(0.3, 0.5), Qt.point(0.5, 0.5), Qt.point(0.7, 0.5)]

    implicitWidth: natural
    implicitHeight: natural

    function jumpTo(on: bool): void { fill.jump(on ? 1 : 0) }
    function shapeMark(): void {
        if (!chosen && !partly)
            return
        if (springs && fill.value > unseen)
            dash.target = partly ? 1 : 0
        else
            dash.jump(partly ? 1 : 0)
    }
    function showState(): void {
        shapeMark()
        if (springs)
            fill.target = chosen || partly ? 1 : 0
        else
            jumpTo(chosen || partly)
    }
    function markPoint(index: int): point {
        const from = tickPoints[index]
        const to = dashPoints[index]
        return Qt.point((from.x + (to.x - from.x) * dash.value) * side, (from.y + (to.y - from.y) * dash.value) * side)
    }

    onChosenChanged: showState()
    onPartlyChanged: showState()
    onSideChanged: mark.requestPaint()
    onMarkColorChanged: mark.requestPaint()
    Component.onCompleted: {
        dash.jump(partly ? 1 : 0)
        jumpTo(chosen || partly)
    }

    Spring {
        id: fill
        feel: Feels.snap
        onValueChanged: mark.requestPaint()
    }
    Spring {
        id: dash
        feel: Feels.snap
        onValueChanged: mark.requestPaint()
    }

    RoundedBox {
        anchors.centerIn: parent
        width: check.side - check.ringWidth
        height: width
        radius: width / 2
        color: "transparent"
        border.width: check.ringWidth
        border.color: Theme.alpha(Theme.fg, check.ringAlpha)
    }
    RoundedBox {
        readonly property real share: Math.max(0, Math.min(check.overgrow, fill.value))
        visible: fill.value > check.unseen
        anchors.centerIn: parent
        width: check.side * share
        height: width
        radius: width / 2
        color: Theme.accent
    }
    Canvas {
        id: mark
        anchors.centerIn: parent
        width: check.side
        height: check.side
        visible: fill.value > check.unseen
        onPaint: {
            const c = getContext("2d")
            c.reset()
            c.globalAlpha = Tokens.unit(fill.value)
            c.strokeStyle = check.markColor
            c.lineWidth = check.tickWidth
            c.lineCap = "round"
            c.lineJoin = "round"
            c.beginPath()
            const start = check.markPoint(0), bend = check.markPoint(1), end = check.markPoint(2)
            c.moveTo(start.x, start.y)
            c.lineTo(bend.x, bend.y)
            c.lineTo(end.x, end.y)
            c.stroke()
        }
    }
}
