pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: osd
    name: "osd"
    layer: LayerSurface.Overlay
    anchors: LayerSurface.AnchorBottom
    keyboard: LayerSurface.KeyboardNone
    exclusiveZone: -1

    readonly property int roomX: Tokens.osdStretchMax + Tokens.shadowRoom[0]
    readonly property int roomTop: Tokens.shadowRoom[1]
    readonly property int roomBottom: Tokens.shadowRoom[2]

    marginBottom: Tokens.osdBottomGap - roomBottom
    implicitWidth: Tokens.osdWidth + 2 * roomX
    implicitHeight: roomTop + Tokens.osdHeight + roomBottom

    property var st: null
    property bool isOpen: false
    property bool hovered: false
    property var drag: null
    property int pushDir: 1
    property double hideAt: 0

    function control(): string { return st && isOpen ? (st.control ?? "") : "" }

    function present(data: var): void {
        if (!data)
            return
        if (drag && st && data.control === st.control)
            return
        const appearing = !isOpen
        const old = st
        const s = Object.assign({ top: 1 }, data)
        st = s
        const same = old !== null && !appearing && old.kind === s.kind && old.icon === s.icon
        if (s.off !== undefined) {
            const target = s.off ? 1 : 0
            if (!same)
                slash.jump(1 - target)
            if (slash.target !== target)
                react(s.off !== (s.icon === "padlock"))
            slash.target = target
        }
        if (s.kind === "level") {
            if (!same)
                bar.jump((s.before !== null && s.before !== undefined ? s.before : s.value) / s.top)
            bar.target = s.value / s.top
            if (!same)
                mute.jump(s.muted ? 1 : 0)
            mute.target = s.muted ? 1 : 0
            if (s.push) {
                if (s.push !== pushDir)
                    stretch.jump(0)
                pushDir = s.push
                stretch.speed += Tokens.osdStretchKick
                content.pushedPastEnd()
            }
        }
        if (appearing) {
            fade.jump(1)
            stretch.jump(0)
            isOpen = true
            shown = true
            setInputItems([pill])
            presence.enter()
        } else if (!same) {
            fade.jump(0)
            fade.target = 1
        }
        keep()
    }

    function react(off: bool): void {
        if (off) {
            pop.speed -= Tokens.osdPopKick
            wobble.speed += wobble.value <= 0 ? Tokens.osdWobbleKick : -Tokens.osdWobbleKick
        } else {
            pop.speed += Tokens.osdPopKick
        }
    }

    function keep(): void {
        hideAt = Clock.monotonic() + Tokens.osdHoldMs / 1000
        if (isOpen && !hideTimer.running) {
            hideTimer.interval = Tokens.osdHoldMs
            hideTimer.start()
        }
    }

    function maybeHide(): void {
        if (hovered || drag)
            hideAt = Clock.monotonic() + Tokens.osdHoldMs / 1000
        const left = hideAt - Clock.monotonic()
        if (left > 0.02) {
            hideTimer.interval = Math.round(left * 1000) + 1
            hideTimer.start()
            return
        }
        hide()
    }

    function hide(): void {
        if (!isOpen)
            return
        isOpen = false
        presence.leave(() => {
            if (osd.isOpen)
                return
            osd.shown = false
            osd.hovered = false
            osd.drag = null
            grow.target = 0
            stretch.target = 0
            for (const s of [bar, stretch, mute, fade, slash, grow, pop, wobble])
                s.jump(s.target)
        })
    }

    function levelAt(x: real): var {
        const x0 = Tokens.osdBarStart + 1, x1 = pill.width - 1 - Tokens.osdBarEnd
        if (x < x0) return [0, x - x0]
        if (x > x1) return [1, x - x1]
        return [(x - x0) / (x1 - x0), 0]
    }

    function dragTo(x: real): void {
        const at = levelAt(x)
        if (at[1]) {
            pushDir = at[1] > 0 ? 1 : -1
            stretch.jump(Math.abs(at[1]) * Tokens.osdDragStretch)
        } else {
            stretch.target = 0
        }
        setBar(at[0])
    }

    function setBar(value: real): void {
        const s = st
        const unmute = !!s.muted && value > 0
        if (unmute) {
            s.muted = false
            mute.target = 0
        }
        s.value = value * s.top
        bar.target = value
        if (s.control === "volume")
            Core.send("audio.set", unmute ? { kind: "sink", volume: s.value, mute: false } : { kind: "sink", volume: s.value })
        else if (s.control === "brightness")
            Core.send("display.brightness", s.screen ? { set: value, screen: s.screen } : { set: value })
    }

    function pressAt(x: real): void {
        if (!control()) {
            drag = null
            return
        }
        drag = { x: x, icon: x < Tokens.osdIconHit, moved: false }
        grow.target = 1
        if (!drag.icon) {
            bar.feel = Feels.track
            dragTo(x)
        }
    }

    function moveTo(x: real): void {
        if (!drag)
            return
        const dx = x - drag.x
        if (Math.abs(dx) > Tokens.osdMoveSlop)
            drag.moved = true
        if (!drag.icon || drag.moved) {
            if (drag.icon) {
                drag.icon = false
                bar.feel = Feels.track
            }
            dragTo(drag.x + dx)
        }
    }

    function release(): void {
        const d = drag
        drag = null
        if (!d)
            return
        if (d.icon && !d.moved && control() === "volume")
            Core.call("osd.volume", { step: "mute" }, Core.logged("osd: volume mute"))
        bar.feel = Feels.glide
        stretch.target = 0
        grow.target = hovered ? 0.5 : 0
        keep()
    }

    function scrollBy(dy: real): bool {
        if (!control())
            return false
        const value = bar.target - dy * Tokens.osdScrollStep
        if (value > 1 || value < 0) {
            const dir = value > 1 ? 1 : -1
            if (dir !== pushDir)
                stretch.jump(0)
            pushDir = dir
            stretch.speed += Tokens.osdStretchKick * Math.min(1, Math.abs(dy))
            content.pushedPastEnd()
        }
        setBar(Math.min(1, Math.max(0, value)))
        keep()
        return true
    }

    Spring { id: bar; essential: true; feel: Feels.glide }
    Spring { id: stretch; essential: true; feel: Feels.stretch }
    Spring { id: mute; essential: true; feel: Feels.glide }
    Spring { id: fade; essential: true; feel: Feels.glide; target: 1; value: 1 }
    Spring { id: slash; feel: Feels.snap }
    Spring { id: pop; feel: Feels.pop }
    Spring { id: wobble; feel: Feels.wobble }
    Spring { id: grow; feel: Feels.glide }

    Connections {
        target: slash
        function onValueChanged() {
            if (slash.target === 0 && slash.value <= 0 && osd.st && osd.st.icon !== "padlock")
                slash.jump(0)
        }
    }

    Timer { id: hideTimer; onTriggered: osd.maybeHide() }

    Topic {
        name: "osd"
        onEvent: (name, data) => { if (name === "osd.show") osd.present(data) }
    }

    Presence {
        id: presence
        width: osd.implicitWidth
        height: osd.implicitHeight
        origin: Qt.point(0.5, (osd.roomTop + Tokens.osdHeight) / osd.implicitHeight)
        lift: Tokens.osdLift
        cache: false

        Item {
            width: osd.implicitWidth
            height: osd.implicitHeight

            Glass {
                id: pill
                objectName: "osd.pill"
                readonly property real s: Tokens.osdStretchMax * Math.tanh(stretch.value / Tokens.osdStretchMax)
                pill: true
                width: Math.round(Tokens.osdWidth + s)
                height: Math.round(Tokens.osdHeight - Tokens.osdStretchSquash * s)
                x: Math.round(osd.pushDir > 0 ? osd.roomX : osd.roomX - s)
                y: Math.round(osd.roomTop + (Tokens.osdHeight - height) / 2)

                OsdContent {
                    id: content
                    width: pill.width - 2
                    height: pill.height - 2
                    status: osd.st
                    fadeValue: fade.value
                    barValue: bar.value
                    muteValue: mute.value
                    slashValue: slash.value
                    popValue: pop.value
                    wobbleValue: wobble.value
                    growValue: grow.value
                }

                HoverHandler {
                    onHoveredChanged: {
                        osd.hovered = hovered
                        if (!osd.drag)
                            grow.target = hovered && osd.control() ? 0.5 : 0
                        if (!hovered)
                            osd.keep()
                    }
                }
                MouseArea {
                    anchors.fill: parent
                    preventStealing: true
                    onPressed: mouse => osd.pressAt(mouse.x)
                    onPositionChanged: mouse => osd.moveTo(mouse.x)
                    onReleased: osd.release()
                    onCanceled: osd.release()
                    onWheel: wheel => { wheel.accepted = osd.scrollBy(-wheel.angleDelta.y / 120) }
                }
            }
        }
    }
}
