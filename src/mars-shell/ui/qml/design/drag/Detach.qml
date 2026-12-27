pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: detach

    property Presence presence: popover ? popover.presence : null
    property Popover popover: null
    property bool throwable: false
    property real carry: 0
    readonly property int movePx: 8
    readonly property real glideFromPx: 0.5
    property bool floating: false
    property bool dragging: false
    property bool pressed: false
    property point pressAt
    property point grab
    property real bottomMargin: 0
    property point dockedTopLeft
    property real dockedX: 0
    property point dockedOrigin
    property point glideAlong
    readonly property real dockedTop: Tokens.barReach + Tokens.gap
    readonly property point glideFeel: Tokens.reducedMotion ? Feels.rigid : Feels.thrown

    function begin(sx: real, sy: real): void {
        catchGlide()
        pressed = true
        dragging = false
        pressAt = Qt.point(sx, sy)
        hand.hold(pressAt)
    }

    function update(sx: real, sy: real): void {
        if (!pressed)
            return
        hand.follow(Qt.point(sx, sy))
        const dx = sx - pressAt.x, dy = sy - pressAt.y
        if (!dragging) {
            if (dx * dx + dy * dy < movePx * movePx)
                return
            if (!floating && !float())
                return
            dragging = true
            grab = Qt.point(presence.x, bottomMargin)
        }
        const p = clamp(grab.x, grab.y, dx, dy)
        presence.shift = Qt.point(p.x - presence.x, bottomMargin - p.y)
        popover.setInputItems([presence.body])
    }

    function end(): void {
        const dropped = dragging && floating
        dragging = false
        pressed = false
        const velocity = hand.letGo()
        if (!dropped)
            return
        const drawn = drawnTopLeft()
        const rest = throwable ? hand.rest(Qt.rect(drawn.x, drawn.y, presence.width, presence.height), velocity, area()) : drawn
        placeAt(rest)
        popover.layer = LayerSurface.Top
        glideFrom(drawn, velocity)
        relayout()
    }

    function area(): rect {
        return Qt.rect(Tokens.gap, dockedTop, popover.width - 2 * Tokens.gap, popover.height - dockedTop - Tokens.gap)
    }

    function clamp(left: real, fromBottom: real, dx: real, dy: real): point {
        const room = area()
        const x = Math.max(room.x, Math.min(left + dx, room.x + room.width - presence.width))
        const lowest = popover.height - room.y - room.height
        const highest = popover.height - room.y - presence.height
        const margin = Math.max(lowest, Math.min(fromBottom - dy, highest))
        return Qt.point(Math.round(x), Math.round(margin))
    }

    function drawnTopLeft(): point {
        return Qt.point(presence.x + presence.shift.x, presence.y + presence.shift.y)
    }

    function placeAt(topLeft: point): void {
        presence.x = Math.round(topLeft.x)
        bottomMargin = Math.round(popover.height - topLeft.y - presence.height)
        presence.shift = Qt.point(0, 0)
    }

    function glideFrom(drawn: point, velocity: point): void {
        const back = Qt.point(drawn.x - presence.x, drawn.y - presence.y)
        const distance = Math.hypot(back.x, back.y)
        if (distance < glideFromPx)
            return
        glideAlong = Qt.point(back.x / distance, back.y / distance)
        const towardRest = -(velocity.x * glideAlong.x + velocity.y * glideAlong.y)
        glide.jump(distance)
        glide.speed = -hand.glideSpeed(distance, towardRest, glideFeel)
        glide.target = 0
    }

    function catchGlide(): void {
        if (!glide.running)
            return
        const drawn = drawnTopLeft()
        glide.stop()
        placeAt(drawn)
    }

    function float(): bool {
        if (!presence || !popover || !popover.window)
            return false
        dockedX = presence.x
        dockedOrigin = presence.origin
        dockedTopLeft = Qt.point(presence.x, presence.y)
        bottomMargin = Math.round(popover.height - presence.y - presence.height)
        presence.y = Qt.binding(() => detach.popover.height - detach.bottomMargin - detach.presence.height)
        popover.keyboard = LayerSurface.KeyboardOnDemand
        floating = true
        popover.floating = true
        relayout()
        return true
    }

    function dock(): void {
        if (!floating)
            return
        glide.stop()
        floating = false
        popover.floating = false
        dragging = false
        pressed = false
        presence.y = Qt.binding(() => detach.dockedTop)
        presence.x = dockedX
        presence.origin = dockedOrigin
        presence.shift = Qt.point(0, 0)
        presence.clearHome()
        popover.layer = LayerSurface.Overlay
        popover.keyboard = LayerSurface.KeyboardExclusive
        popover.setInputItems([])
    }

    function relayout(): void {
        if (!floating || dragging || presence.tripping)
            return
        if (presence.y < dockedTop)
            bottomMargin = Math.max(Tokens.gap, Math.round(bottomMargin - (dockedTop - presence.y)))
        popover.setInputItems([presence.body])
        presence.setHome(dockedTopLeft.x - presence.x, dockedTopLeft.y - presence.y)
    }

    function keepOnScreen(): void {
        if (!floating || dragging)
            return
        catchGlide()
        const p = clamp(presence.x, bottomMargin, 0, 0)
        presence.x = p.x
        bottomMargin = p.y
        relayout()
    }

    property Throw hand: Throw { carry: detach.carry }

    property Connections _layout: Connections {
        target: detach.presence
        function onYChanged() { detach.relayout() }
        function onXChanged() { detach.relayout() }
        function onHeightChanged() { detach.relayout() }
        function onWidthChanged() { detach.relayout() }
    }
    property Connections _closed: Connections {
        target: detach.popover
        function onGone() { detach.dock() }
        function onSizeChanged() { Qt.callLater(detach.keepOnScreen) }
    }

    property MouseArea _area: MouseArea {
        parent: detach.presence ? detach.presence.body : null
        anchors.fill: parent
        z: -0.5
        preventStealing: true
        onPressed: mouse => {
            const p = mapToItem(null, mouse.x, mouse.y)
            detach.begin(p.x, p.y)
        }
        onPositionChanged: mouse => {
            const p = mapToItem(null, mouse.x, mouse.y)
            detach.update(p.x, p.y)
        }
        onReleased: detach.end()
        onCanceled: detach.end()

        Spring {
            id: glide
            essential: true
            feel: detach.glideFeel
            onValueChanged: {
                if (!detach.floating || detach.dragging)
                    return
                detach.presence.shift = Qt.point(detach.glideAlong.x * glide.value, detach.glideAlong.y * glide.value)
                detach.popover.setInputItems([detach.presence.body])
            }
        }
    }
}
