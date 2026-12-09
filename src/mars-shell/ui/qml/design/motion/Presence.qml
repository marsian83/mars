pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: presence

    property point origin: Qt.point(0.5, 0.5)
    property point originPx: Qt.point(-1, -1)
    property real lift: 0
    property real shrink: 0.90
    property bool cache: true
    property point shift: Qt.point(0, 0)
    default property alias content: held.data
    readonly property bool moving: scaling.running || rise.running || alpha.running || trip.running
    readonly property bool leaving: alpha.target === 0 && !tripping
    readonly property bool shownFully: !moving && alpha.value >= 1
    readonly property alias body: held
    property bool tripping: false
    property point home: Qt.point(0, 0)
    property bool hasHome: false
    property bool fitsCard: false
    property point holdAt: Qt.point(0, 0)
    readonly property Glass card: fitsCard ? cardIn(held.children) : null

    readonly property real enterScale: Tokens.reducedMotion ? 1 : shrink
    readonly property real enterLift: Tokens.reducedMotion ? 0 : lift
    readonly property real leaveScale: Tokens.reducedMotion ? 1 : 1 - (1 - shrink) * 0.6
    readonly property real leaveLift: Tokens.reducedMotion ? 0 : lift * 0.75

    signal gone()

    implicitWidth: held.childrenRect.width
    implicitHeight: held.childrenRect.height

    property var _then: null
    readonly property real inPlacePx: 0.5
    readonly property real inPlaceSpeed: 30
    readonly property real goneBelow: 0.02
    readonly property real homeReached: 0.97

    function cardIn(items: list<Item>): Glass {
        for (let i = 0; i < items.length; ++i) {
            const glass = items[i] as Glass
            if (glass)
                return glass
        }
        return null
    }

    function enter(): void {
        if (card && (alpha.value < goneBelow || (!moving && alpha.value >= 1)))
            card.settleSize()
        _then = null
        limit.stop()
        if (tripping) {
            trip.target = 0
            ticker.running = true
            return
        }
        if (!moving && alpha.value >= 1) {
            scaling.jump(enterScale)
            rise.jump(enterLift)
            alpha.jump(0)
        }
        if (Tokens.reducedMotion) {
            scaling.jump(1)
            rise.jump(0)
        }
        scaling.feel = Feels.enter
        rise.feel = Feels.enter
        scaling.target = 1
        rise.target = 0
        alpha.target = 1
        ticker.running = true
    }

    function leave(then: var): void {
        _then = then ?? null
        if (hasHome && !Tokens.reducedMotion) {
            tripping = true
            trip.target = 1
            ticker.running = true
            limit.restart()
            return
        }
        scaling.feel = Feels.leave
        rise.feel = Feels.leave
        scaling.target = leaveScale
        rise.target = leaveLift
        alpha.target = 0
        ticker.running = true
        limit.restart()
    }

    function setHome(dx: real, dy: real): void {
        if (!tripping) {
            home = Qt.point(dx, dy)
            hasHome = true
        }
    }

    function clearHome(): void {
        if (!tripping)
            hasHome = false
    }

    function settle(): void {
        limit.stop()
        ticker.running = false
        _then = null
        if (tripping) {
            tripping = false
            hasHome = false
            trip.jump(0)
        }
        scaling.jump(1)
        rise.jump(0)
        alpha.jump(1)
    }

    function _finishLeave(): void {
        limit.stop()
        ticker.running = false
        scaling.stop()
        rise.stop()
        alpha.jump(0)
        if (tripping) {
            tripping = false
            hasHome = false
            trip.jump(0)
            scaling.jump(leaveScale)
            rise.jump(leaveLift)
        }
        const then = _then
        _then = null
        gone()
        if (then)
            then()
    }

    function drawnOrigin(): point {
        const travelled = tripping ? trip.value : 0
        return Qt.point(x + drawn.ox - drawn.room[0] + shift.x + home.x * travelled,
                        y + drawn.oy - drawn.room[1] + rise.value + shift.y + home.y * travelled)
    }

    function _inPlace(): bool {
        const size = Math.max(width, height, 1)
        const off = Math.abs(scaling.value - 1) * size + Math.abs(rise.value)
        const pxPerSecond = Math.abs(scaling.speed) * size + Math.abs(rise.speed)
        return off < inPlacePx && pxPerSecond < inPlaceSpeed && alpha.value > 0.99
    }

    Binding {
        target: presence.card
        property: "fitsContent"
        value: true
        when: presence.card !== null
    }
    Binding {
        target: presence.card
        property: "holdAt"
        value: presence.holdAt
        when: presence.card !== null
    }

    Spring { id: scaling; feel: Feels.enter; target: 1 }
    Spring { id: rise; feel: Feels.enter; target: 0 }
    Spring { id: alpha; feel: Feels.fade; target: 1 }
    Spring { id: trip; feel: Feels.glide; target: 0 }

    Timer {
        id: limit
        interval: Feels.leaveLimitMs
        onTriggered: presence._finishLeave()
    }

    FrameTicker {
        id: ticker
        onTick: dt => {
            if (Shell.trace) {
                const at = presence.drawnOrigin()
                Shell.log(`presence ${presence.objectName} t=${Shell.now().toFixed(4)} dt=${dt.toFixed(4)} scale=${scaling.value.toFixed(4)} lift=${rise.value.toFixed(2)} alpha=${alpha.value.toFixed(3)} size=${presence.width.toFixed(0)}x${presence.height.toFixed(0)} origin=${at.x.toFixed(1)},${at.y.toFixed(1)} trip=${trip.value.toFixed(3)}`)
            }
            if (presence.tripping) {
                const p = trip.value
                scaling.jump(1 - Feels.tripShrink * p)
                rise.jump(0)
                alpha.jump(Math.min(1, Math.max(0, 1 - p * p * p)))
                const going = trip.target > 0
                if (going && p >= presence.homeReached) {
                    running = false
                    presence._finishLeave()
                } else if (!going && !trip.running) {
                    running = false
                    presence.tripping = false
                }
                return
            }
            const leaving = alpha.target === 0
            if (leaving && alpha.value < presence.goneBelow) {
                running = false
                presence._finishLeave()
            } else if (!leaving && presence._inPlace()) {
                scaling.jump(1)
                rise.jump(0)
                alpha.jump(1)
                running = false
            } else if (!scaling.running && !rise.running && !alpha.running) {
                running = false
                if (leaving)
                    presence._finishLeave()
            }
        }
    }

    Item {
        id: drawn
        property bool blurGate: !presence.leaving || alpha.value >= 0.5
        readonly property var room: Tokens.shadowRoom
        x: -room[0]
        y: -room[1]
        width: presence.width + 2 * room[0]
        height: presence.height + room[1] + room[2]
        opacity: Math.min(1, Math.max(0, alpha.value))
        visible: opacity > 0
        layer.enabled: presence.cache && presence.moving
        layer.smooth: true
        layer.mipmap: true
        readonly property real ox: room[0] + (presence.originPx.x >= 0 ? presence.originPx.x : presence.width * presence.origin.x)
        readonly property real oy: room[1] + (presence.originPx.y >= 0 ? presence.originPx.y : presence.height * presence.origin.y)
        transform: [
            Scale {
                origin.x: drawn.ox
                origin.y: drawn.oy
                xScale: scaling.value
                yScale: scaling.value
            },
            Translate {
                x: presence.shift.x + (presence.tripping ? presence.home.x * trip.value : 0)
                y: rise.value + presence.shift.y + (presence.tripping ? presence.home.y * trip.value : 0)
            }
        ]

        Item {
            id: held
            x: drawn.room[0]
            y: drawn.room[1]
            width: presence.width
            height: presence.height
        }
    }
}
