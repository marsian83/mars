pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: swipe

    property var ways: [-1, 1]
    property bool collapse: false
    property bool dragged: false
    property string subject
    default property alias content: holder.data
    signal away()

    readonly property real awayShare: 0.35
    readonly property real flick: 500
    readonly property real axisPx: 6
    readonly property int letGoMs: 200
    readonly property int speedMs: 80
    readonly property real blocked: 24
    readonly property real overshootOut: 1.05
    readonly property real goneBelow: 0.01

    property string axis: ""
    property real travelX: 0
    property real travelY: 0
    property real raw: 0
    property var samples: []
    property int going: 0
    property bool gone: false
    property bool dropped: false

    implicitWidth: holder.childrenRect.width
    implicitHeight: Math.round(holder.childrenRect.height * fold.value)

    function shown(r: real): real {
        if (ways.indexOf(Math.sign(r) || 1) >= 0)
            return r
        return Math.sign(r) * blocked * (1 - 1 / (Math.abs(r) / (2 * blocked) + 1))
    }

    function pickAxis(dx: real, dy: real): string {
        if (axis === "") {
            travelX += dx
            travelY += dy
            if (Math.hypot(travelX, travelY) >= axisPx)
                axis = Math.abs(travelX) > Math.abs(travelY) ? "x" : "y"
        }
        return axis
    }

    function follow(r: real): void {
        slide.stop()
        raw = r
        const now = Clock.monotonic()
        samples = samples.filter(s => now - s[0] < speedMs / 1000).concat([[now, r]])
        slide.jump(shown(r))
    }

    function letGo(): void {
        silence.stop()
        const picked = axis
        axis = ""
        travelX = travelY = 0
        if (dropped) {
            dropped = false
            return
        }
        if (picked !== "x" || going)
            return
        let speed = 0
        const now = Clock.monotonic()
        if (samples.length > 1 && now - samples[samples.length - 1][0] < speedMs / 1000) {
            const a = samples[0], b = samples[samples.length - 1]
            speed = (b[1] - a[1]) / Math.max(b[0] - a[0], 1e-3)
        }
        samples = []
        const way = raw ? Math.sign(raw) : (Math.sign(speed) || 1)
        const out = speed * way
        const far = Math.abs(raw) > awayShare * Math.max(1, width)
        const allowed = ways.indexOf(way) >= 0
        if (allowed && (out > flick || (far && out > -flick))) {
            going = way
            slide.feel = Feels.leave
            slide.target = way * width * overshootOut
        } else {
            slide.feel = Feels.stretch
            slide.target = 0
        }
        slide.speed = allowed ? speed : 0
        raw = 0
    }

    function back(): void {
        dropped = drag.active || axis === "x"
        going = 0
        gone = false
        raw = 0
        samples = []
        slide.feel = Feels.stretch
        slide.target = 0
        fold.target = 1
    }

    function settle(): void {
        silence.stop()
        dropped = dropped && drag.active
        axis = ""
        raw = 0
        samples = []
        if (going)
            finish()
        else
            slide.jump(0)
    }

    function arrived(): void {
        if (!going)
            return
        if (collapse)
            fold.target = 0
        else
            finish()
    }

    function finish(): void {
        if (gone)
            return
        gone = true
        fold.jump(0)
        away()
    }

    Spring {
        id: slide
        essential: true
        feel: Feels.stretch
        onValueChanged: {
            if (swipe.going && Math.abs(value) >= swipe.width && running) {
                jump(target)
                swipe.arrived()
            }
        }
        onSettled: swipe.arrived()
    }
    Spring {
        id: fold
        feel: Feels.glide
        target: 1
        onValueChanged: if (swipe.going && value < swipe.goneBelow) swipe.finish()
    }

    property CardFollows follows: CardFollows { item: swipe; moving: fold.running }

    Timer { id: silence; interval: swipe.letGoMs; onTriggered: swipe.letGo() }

    onSubjectChanged: back()

    function wheeled(pixels: point, phase: int): bool {
        if (phase === Qt.ScrollBegin || phase === Qt.ScrollEnd) {
            letGo()
            return false
        }
        if (going || phase === Qt.NoScrollPhase || pickAxis(-pixels.x, -pixels.y) !== "x")
            return false
        SwipeHold.take(swipe)
        if (dropped) {
            silence.restart()
            return true
        }
        follow(raw + pixels.x)
        silence.restart()
        return true
    }

    function wheeledUnderPointer(pixels: point, phase: int): bool {
        if (phase === Qt.NoScrollPhase)
            return false
        const held = SwipeHold.swipe as Swipe
        const begins = phase === Qt.ScrollBegin || !SwipeHold.taken
        const strayed = !begins && phase !== Qt.ScrollEnd && !SwipeHold.keep(pixels, axisPx)
        if (strayed && held !== swipe)
            axis = "y"
        if (begins || strayed) {
            SwipeHold.end()
            return wheeled(pixels, phase)
        }
        if (phase === Qt.ScrollEnd)
            SwipeHold.end()
        if (held)
            held.wheeled(pixels, phase)
        return true
    }

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.NoButton
        onWheel: event => event.accepted = swipe.wheeledUnderPointer(event.pixelDelta, event.phase)
    }

    DragHandler {
        id: drag
        target: null
        yAxis.enabled: false
        dragThreshold: swipe.axisPx
        property real from: 0
        onActiveChanged: {
            if (active) {
                swipe.dragged = true
                swipe.axis = "x"
                from = swipe.raw
            } else {
                swipe.letGo()
            }
        }
        onTranslationChanged: if (active && !swipe.going && !swipe.dropped) swipe.follow(from + translation.x)
    }
    TapHandler { onPressedChanged: if (pressed) swipe.dragged = false }

    onVisibleChanged: if (!visible) settle()

    Item {
        id: holder
        width: swipe.width
        height: childrenRect.height
        x: slide.value
        opacity: Math.max(0, 1 - Math.abs(slide.value) / Math.max(1, swipe.width))
    }
    clip: fold.value < 1
}
