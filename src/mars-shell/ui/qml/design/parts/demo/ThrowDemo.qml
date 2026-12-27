pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: demo

    required property real carry

    readonly property bool playing: OnScreen.shown
    readonly property bool still: Tokens.reducedMotion
    readonly property rect area: Qt.rect(Tokens.demoGapsOut, Tokens.demoBarHeight + Tokens.demoGapsOut,
        width - 2 * Tokens.demoGapsOut, height - Tokens.demoBarHeight - 2 * Tokens.demoGapsOut)
    readonly property real widthShare: 0.36
    readonly property real heightShare: 0.42
    readonly property size windowSize: Qt.size(Math.round(area.width * widthShare), Math.round(area.height * heightShare))
    readonly property point grabShare: Qt.point(0.5, 0.3)
    readonly property real handSeconds: 0.24
    readonly property real followPx: 14
    readonly property real screenWidth: 1920
    readonly property real lifeSize: screenWidth / area.width
    readonly property var flings: [
        { from: [0.9, 0.45], flick: [-1.0, 0.05] },
        { from: [0.05, 0.9], flick: [0.9, -0.5] },
        { from: [0.15, 0.35], flick: [2.6, 0] },
        { from: [0.9, 0.1], flick: [-0.8, 0.6] }
    ]
    readonly property var beats: [
        { wait: 450, act: () => demo.pointing = true },
        { wait: 420, act: () => demo.held = true },
        { wait: 160, act: () => pull.restart() },
        { wait: demo.handSeconds * 1000, act: () => demo.letGo() },
        { wait: 350, act: () => demo.pointing = false },
        { wait: 1500, act: () => demo.fadeTo((demo.throwIndex + 1) % demo.flings.length) }
    ]

    property int throwIndex: 0
    property int beat: 0
    property bool ending: false
    property bool pointing: false
    property bool held: false
    property point rest
    property point pointerAt
    property point grabbedAt
    property real pulled: 0
    readonly property point flickSpeed: Qt.point(flings[throwIndex].flick[0] * area.width, flings[throwIndex].flick[1] * area.width)

    function spot(share: var): point {
        return Qt.point(area.x + share[0] * (area.width - windowSize.width), area.y + share[1] * (area.height - windowSize.height))
    }
    function grabbed(at: point): point {
        return Qt.point(at.x + windowSize.width * grabShare.x, at.y + windowSize.height * grabShare.y)
    }
    function begin(): void {
        ending = false
        beat = 0
        pointing = false
        held = false
        pull.stop()
        pulled = 0
        grabbedAt = spot(flings[throwIndex].from)
        rest = still ? landing(grabbedAt) : grabbedAt
        pointerAt = grabbed(rest)
        scenery.active = false
        scenery.active = true
        veil.target = 1
        if (still)
            clock.stop()
        else
            schedule()
    }
    function schedule(): void {
        clock.interval = ending ? Tokens.demoVeilMs : beats[beat].wait
        clock.restart()
    }
    function advance(): void {
        if (ending) {
            begin()
            return
        }
        const now = beats[beat]
        beat += 1
        now.act()
        schedule()
    }
    function fadeTo(index: int): void {
        throwIndex = index
        ending = true
        veil.target = 0
    }
    function dragTo(share: real): void {
        const reach = share * share * handSeconds / 2
        rest = Qt.point(grabbedAt.x + flickSpeed.x * reach, grabbedAt.y + flickSpeed.y * reach)
        pointerAt = grabbed(rest)
        const thrown = scenery.item as DemoWindow
        thrown.pin(rest)
    }
    function scaled(r: rect): rect {
        return Qt.rect(r.x * lifeSize, r.y * lifeSize, r.width * lifeSize, r.height * lifeSize)
    }
    function landing(from: point): point {
        const onScreen = hand.rest(scaled(Qt.rect(from.x, from.y, windowSize.width, windowSize.height)),
            Qt.point(flickSpeed.x * lifeSize, flickSpeed.y * lifeSize), scaled(area))
        return Qt.point(onScreen.x / lifeSize, onScreen.y / lifeSize)
    }
    function letGo(): void {
        const from = Qt.point(rest.x, rest.y)
        const end = landing(from)
        const along = Qt.point(end.x - from.x, end.y - from.y)
        const distance = Math.hypot(along.x, along.y)
        const speed = Math.hypot(flickSpeed.x, flickSpeed.y)
        const thrown = scenery.item as DemoWindow
        held = false
        rest = end
        pointerAt = Qt.point(pointerAt.x + flickSpeed.x / speed * followPx, pointerAt.y + flickSpeed.y / speed * followPx)
        if (distance < 1)
            return
        const towardRest = (flickSpeed.x * along.x + flickSpeed.y * along.y) / distance
        const capped = hand.glideSpeed(distance * lifeSize, towardRest * lifeSize, Tokens.springy(Feels.thrown)) / lifeSize
        thrown.fling(Qt.point(along.x / distance * capped, along.y / distance * capped))
    }

    onPlayingChanged: playing ? begin() : clock.stop()
    onStillChanged: if (playing) begin()
    onCarryChanged: {
        if (!playing || ending)
            return
        if (still) {
            begin()
            return
        }
        fadeTo(throwIndex)
        schedule()
    }
    Component.onCompleted: if (playing) begin()

    Timer { id: clock; onTriggered: demo.advance() }
    Throw { id: hand; carry: demo.carry }
    Spring { id: veil; feel: Feels.fade; target: 1 }
    NumberAnimation {
        id: pull
        target: demo
        property: "pulled"
        from: 0
        to: 1
        duration: demo.handSeconds * 1000
    }
    onPulledChanged: if (held) dragTo(pulled)

    DemoStage {
        id: stage
        anchors.fill: parent

        DemoBar {
            width: stage.width
            height: Tokens.demoBarHeight
            workspace: 0
            occupied: [0]
        }
        Loader {
            id: scenery
            opacity: Math.max(0, veil.value)
            active: false
            sourceComponent: DemoWindow {
                app: "chat"
                deskName: "Notes"
                deskZoom: demo.width / Tokens.deskScreenWidth
                place: Qt.rect(demo.rest.x, demo.rest.y, demo.windowSize.width, demo.windowSize.height)
                focused: true
                lifted: true
                held: demo.held
                moveFeel: Tokens.springy(Feels.thrown)
            }
        }
        DemoPointer {
            at: demo.pointerAt
            shown: demo.pointing
            pressed: demo.held
            brisk: demo.held
        }
    }
}
