pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: pager

    property int at: -1
    property var entries: []
    property var keyOf: (entry, index) => index
    property string currentKey
    property alias pageDelegate: slots.delegate
    property bool fingersTurn: true
    property PagerPage current: null
    readonly property int count: entries.length
    readonly property real offsetNow: offset.value
    default property alias content: steady.data
    signal stepped(int by)
    signal scrolled(point pixels, point angle, bool phased, point at, bool zooms)
    signal tapped(point at)
    signal lifted()

    readonly property real turnShare: 0.25
    readonly property real flick: 400
    readonly property real gap: 24
    readonly property real switchShare: 0.55
    readonly property real claimPx: 8
    readonly property real furthest: 2
    readonly property int speedMs: 100
    readonly property int stillMs: 60
    readonly property real shortestSpan: 0.005
    readonly property int letGoMs: 200
    readonly property real page: width + gap
    readonly property real towardNext: -offset.value

    property real raw: 0
    property var samples: []
    property bool holding: false
    property bool handLed: false
    property bool carrying: false
    property int switched: 0
    property string stroke: ""
    property point unclaimed: Qt.point(0, 0)
    property real dragFrom: 0

    clip: true

    function beside(by: int): bool {
        return at >= 0 && at + by >= 0 && at + by < entries.length
    }
    function stretched(px: real): real {
        return Tokens.resisted(px, Math.max(1, width))
    }

    function arrange(): void {
        at = entries.findIndex((entry, index) => String(keyOf(entry, index)) === currentKey)
        if (!slots.itemAt(slots.count - 1) || (at < 0 && entries.length > 0))
            return
        const pages = Array.from({ length: slots.count }, (_, slot) => slots.itemAt(slot) as PagerPage)
        const wanted = [-1, 1, 0].filter(place => beside(place))
                                 .map(place => ({ place: place, entry: entries[at + place], key: String(keyOf(entries[at + place], at + place)) }))
        const unclaimed = pages.slice()
        for (const one of wanted) {
            const held = unclaimed.findIndex(page => page.entry !== null && page.key === one.key)
            if (held >= 0)
                one.page = unclaimed.splice(held, 1)[0]
        }
        for (const one of wanted) {
            const page = one.page ?? unclaimed.shift()
            page.key = one.key
            page.place = one.place
            page.entry = one.entry
        }
        for (const page of unclaimed)
            page.entry = null
        current = pages.find(page => page.entry !== null && page.place === 0) ?? null
    }

    function hold(): void {
        offset.stop()
        holding = true
        handLed = true
        switched = 0
        raw = offset.value * page
        samples = []
    }
    function follow(fingers: real): void {
        raw = fingers
        const now = Clock.monotonic()
        samples = samples.filter(sample => now - sample[0] < speedMs / 1000).concat([[now, fingers]])
        const shownPx = beside(fingers > 0 ? -1 : 1) ? fingers : stretched(fingers)
        offset.jump(Math.max(-page, Math.min(page, shownPx)) / page)
    }
    function fingerSpeed(): real {
        if (samples.length < 2)
            return 0
        const first = samples[0], last = samples[samples.length - 1]
        if (last[0] - first[0] <= shortestSpan || Clock.monotonic() - last[0] >= stillMs / 1000)
            return 0
        return (last[1] - first[1]) / (last[0] - first[0])
    }
    function turnFor(moved: real, speed: real): int {
        const flung = Math.abs(speed) > flick
        if (Math.abs(moved) > turnShare && !(flung && Math.sign(speed) !== Math.sign(moved)))
            return Math.round(-moved) || (moved > 0 ? -1 : 1)
        return flung ? (speed > 0 ? -1 : 1) : 0
    }
    function letGo(): void {
        silence.stop()
        holding = false
        const speed = fingerSpeed()
        samples = []
        const target = switched - turnFor(offset.value - switched, speed)
        offset.target = target !== 0 && beside(-Math.round(target)) ? target : 0
        offset.speed = speed / page
    }
    function turn(by: int): void {
        if (holding)
            return
        handLed = false
        let target = Math.max(-furthest, Math.min(furthest, (offset.running ? offset.target : 0) - by))
        while (target !== 0 && !beside(-Math.round(target)))
            target -= Math.sign(target)
        offset.target = target
    }

    function switchIfOver(): void {
        for (const by of [1, -1]) {
            if (-offset.value * by > switchShare && beside(by)) {
                switchTo(by)
                return
            }
        }
    }
    function switchTo(by: int): void {
        carrying = true
        stepped(by)
        carrying = false
        if (holding) {
            switched += by
            offset.jump(offset.value + by)
        } else {
            offset.target += by
            offset.value += by
        }
        raw += by * page
        dragFrom += by * page
        samples = samples.map(sample => [sample[0], sample[1] + by * page])
    }

    function strokeMoved(pixels: point, angle: point, at: point, zooms: bool): void {
        silence.restart()
        const moved = Qt.point(unclaimed.x + pixels.x, unclaimed.y + pixels.y)
        if (stroke === "") {
            unclaimed = moved
            if (fingersTurn && Math.hypot(moved.x, moved.y) < claimPx)
                return
            unclaimed = Qt.point(0, 0)
            stroke = fingersTurn && Math.abs(moved.x) > Math.abs(moved.y) ? "pages" : "content"
            if (stroke === "pages")
                hold()
        }
        if (stroke === "pages")
            follow(raw + moved.x)
        else
            scrolled(moved, angle, true, at, zooms)
    }
    function wheeled(pixels: point, angle: point, phase: int, at: point, zooms: bool): void {
        if (phase === Qt.NoScrollPhase && angle.x !== 0 && angle.y === 0)
            turn(angle.x > 0 ? -1 : 1)
        else if (phase === Qt.NoScrollPhase)
            scrolled(pixels, angle, false, at, zooms)
        else if (phase === Qt.ScrollEnd)
            strokeEnded()
        else
            strokeMoved(pixels, angle, at, zooms)
    }
    function strokeEnded(): void {
        silence.stop()
        if (stroke === "pages")
            letGo()
        else if (stroke === "content")
            lifted()
        stroke = ""
        unclaimed = Qt.point(0, 0)
    }

    onCurrentKeyChanged: {
        arrange()
        if (!holding && !carrying)
            offset.jump(0)
    }
    onEntriesChanged: arrange()

    Spring {
        id: offset
        essential: pager.handLed
        feel: Feels.page
        onValueChanged: pager.switchIfOver()
    }
    Timer { id: silence; interval: pager.letGoMs; onTriggered: pager.strokeEnded() }

    Repeater {
        id: slots
        model: 3
        onItemAdded: (index, item) => {
            (item as PagerPage).pager = pager
            pager.arrange()
        }
    }
    Item {
        id: steady
        anchors.fill: parent
    }
    Item {
        anchors.fill: parent
        WheelHandler {
            id: fingersWheel
            target: null
            orientation: Qt.Horizontal | Qt.Vertical
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
            onWheel: event => pager.wheeled(event.pixelDelta, event.angleDelta, event.phase, fingersWheel.point.position,
                                            (event.modifiers & Qt.ControlModifier) !== 0)
        }
        DragHandler {
            target: null
            enabled: pager.fingersTurn
            yAxis.enabled: false
            dragThreshold: pager.claimPx
            onActiveChanged: {
                if (!active) {
                    pager.letGo()
                    return
                }
                pager.hold()
                pager.dragFrom = pager.raw - translation.x
            }
            onTranslationChanged: if (active) pager.follow(pager.dragFrom + translation.x)
        }
        TapHandler {
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: eventPoint => pager.tapped(eventPoint.position)
        }
    }
}
