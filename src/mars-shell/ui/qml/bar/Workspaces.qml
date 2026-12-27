pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: strip

    property RowModel slots: null
    signal pick(int num)

    property var list: []
    property string active: ""
    property var widenings: ({})
    property bool placed: false
    property var following: null
    property string hover: ""
    property int frame: 0
    readonly property real settledTotal: {
        frame
        let t = 0
        for (const s of list)
            t += slotWidth(s, true) + 2 * Tokens.workspaceMargin
        return t
    }

    readonly property real fillHeight: height - 2 * Tokens.workspaceMargin
    readonly property rect fill: {
        frame
        const start = fillInset(list[0])
        return Qt.rect(start, Tokens.workspaceMargin, width - fillInset(list[list.length - 1]) - start, fillHeight)
    }

    function fillInset(endSlot: var): real {
        const widening = endSlot ? widenings[endSlot.id] : null
        return Tokens.workspaceMargin - Tokens.workspaceHoverReach * (1 - (widening ? widening.value : 0))
    }

    implicitWidth: settledTotal
    implicitHeight: Tokens.barHeight

    FontMetrics {
        id: textMetrics
        font.family: Tokens.fontText
        font.pixelSize: Tokens.barText
        font.weight: Tokens.weight
        font.features: { "tnum": 1 }
        onFontChanged: strip.remeasure()
    }
    FontMetrics {
        id: glyphMetrics
        font.family: Tokens.fontGlyph
        font.pixelSize: Tokens.barText
        font.weight: Tokens.weight
    }
    FontMetrics {
        id: marsIconMetrics
        font.family: Tokens.fontMarsIcons
        font.pixelSize: Tokens.barText
        font.weight: Tokens.weight
        onFontChanged: strip.remeasure()
    }

    Component {
        id: wideSpring
        Spring { feel: Feels.glide }
    }

    PillEdges {
        id: edges
        onLeftChanged: strip.frame++
        onRightChanged: strip.frame++
    }

    MarkHandover { id: handover }

    function slotWidth(s: var, settled: bool): real {
        const sp = widenings[s.id]
        const wide = sp ? (settled ? sp.target : sp.value) : 0
        return plainWidth(s) + Tokens.workspaceActiveExtra * wide
    }

    function metricsOf(label: string): FontMetrics {
        if (!Tokens.isGlyph(label))
            return textMetrics
        return Tokens.glyphFamily(label) === Tokens.fontMarsIcons ? marsIconMetrics : glyphMetrics
    }

    function plainWidth(s: var): real {
        return Math.max(Tokens.workspaceMinSlot, Math.ceil(metricsOf(s.label).advanceWidth(s.label)) + 2 * Tokens.workspaceLabelPad)
    }

    function layout(settled: bool): var {
        let x = -settledTotal / 2
        const out = []
        for (const s of list) {
            const w = slotWidth(s, settled)
            x += Tokens.workspaceMargin
            out.push({ id: s.id, x0: x, x1: x + w })
            x += w + Tokens.workspaceMargin
        }
        return out
    }

    function rectOf(id: string, settled: bool): var {
        for (const r of layout(settled))
            if (r.id === id)
                return r
        return null
    }

    function slotAt(cx: real): string {
        for (const r of layout(false))
            if (r.x0 - Tokens.workspaceMargin <= cx && cx <= r.x1 + Tokens.workspaceMargin)
                return r.id
        return ""
    }

    function read(): void {
        if (!slots)
            return
        const rows = slots.all()
        const ids = rows.map(r => r.id)
        const labelled = slot => [slot.id, slot.label]
        const before = JSON.stringify(list.map(labelled))
        let act = ""
        const fresh = []
        const springs = widenings
        for (const r of rows) {
            if (r.active)
                act = r.id
            fresh.push({ id: r.id, label: r.label, empty: r.empty })
            if (!springs[r.id])
                springs[r.id] = wideSpring.createObject(strip, { target: 0 })
        }
        for (const id of Object.keys(springs))
            if (ids.indexOf(id) < 0) {
                springs[id].destroy()
                delete springs[id]
            }
        widenings = springs
        const resized = JSON.stringify(rows.map(labelled)) !== before
        list = fresh
        const left = active
        const moved = act !== active
        active = act
        if (moved && following && handover.fades)
            handover.passed(left, act)
        if (moved)
            following = null
        if (following) {
            follow(following.toward, following.amount)
            return
        }
        for (const s of list) {
            const sp = widenings[s.id]
            sp.feel = Feels.glide
            sp.target = s.id === active ? 1 : 0
            if (!placed)
                sp.jump(sp.target)
        }
        if (moved || resized || !placed)
            aim(!placed || !mapped)
        frame++
    }

    readonly property bool mapped: visible && Window.window !== null && Window.window.visible

    function aim(jump: bool): void {
        const t = active !== "" ? rectOf(active, true) : null
        if (!t)
            return
        if (jump) {
            edges.jumpTo(t.x0, t.x1)
            placed = true
            return
        }
        edges.slideTo(t.x0, t.x1)
    }

    function remeasure(): void {
        frame++
        if (placed && !following)
            aim(true)
    }

    function follow(toward: string, pages: real): void {
        let amount = Math.min(pages, 1)
        if (active === "" || !placed || !widenings[toward]) {
            toward = active
            amount = 0
        }
        following = { toward: toward, amount: amount }
        if (handover.fades) {
            fadeToward(toward, amount)
            return
        }
        for (const s of list) {
            const sp = widenings[s.id]
            sp.feel = Feels.track
            sp.target = (s.id === active ? 1 - amount : 0) + (s.id === toward ? amount : 0)
        }
        const here = rectOf(active, true), there = rectOf(toward, true)
        if (!here || !there)
            return
        const a = list.find(s => s.id === active), b = list.find(s => s.id === toward)
        const width = (plainWidth(a) + Tokens.workspaceActiveExtra) * (1 - amount) + (plainWidth(b) + Tokens.workspaceActiveExtra) * amount
        const centre = (here.x0 + here.x1) / 2 * (1 - amount) + (there.x0 + there.x1) / 2 * amount
        edges.track(centre - width / 2, centre + width / 2)
    }

    function release(): void {
        if (!following)
            return
        following = null
        handover.letGo()
        markActive()
    }

    function markActive(): void {
        for (const s of list) {
            const sp = widenings[s.id]
            sp.feel = Feels.glide
            sp.target = s.id === active ? 1 : 0
        }
        aim(false)
    }

    function fadeToward(toward: string, amount: real): void {
        markActive()
        if (toward === active)
            handover.letGo()
        else
            handover.follow(toward, amount)
    }

    Connections {
        target: strip.slots
        function onModelReset() { strip.read() }
        function onRowsInserted() { strip.read() }
        function onRowsRemoved() { strip.read() }
        function onRowsMoved() { strip.read() }
        function onDataChanged() { strip.read() }
    }
    onSlotsChanged: read()
    Component.onCompleted: read()

    FrameTicker {
        running: {
            strip.frame
            for (const id in strip.widenings)
                if (strip.widenings[id].running)
                    return true
            return false
        }
        onTick: strip.frame++
    }

    readonly property var geometry: { frame; return layout(false) }
    readonly property real cx: width / 2

    RoundedBox {
        readonly property var r: strip.hover !== "" && strip.hover !== strip.active ? strip.rectOf(strip.hover, false) : null
        visible: r !== null
        x: r ? strip.cx + r.x0 - Tokens.workspaceHoverReach : 0
        y: Tokens.workspaceMargin
        width: r ? r.x1 - r.x0 + 2 * Tokens.workspaceHoverReach : 0
        height: strip.fillHeight
        radius: Math.min(Tokens.pill, height / 2)
        color: Theme.alpha(Theme.fg, Tokens.hoverBare)
    }

    Repeater {
        model: strip.slots
        delegate: Text {
            required property var row
            readonly property var r: { strip.frame; return strip.rectOf(row.id, false) }
            x: r ? (strip.cx + (r.x0 + r.x1) / 2 - implicitWidth / 2) : 0
            height: strip.height
            verticalAlignment: Text.AlignVCenter
            text: row.label
            color: row.empty && !row.active ? Theme.alpha(Theme.fg, Tokens.tertiaryAlpha) : Theme.fg
            font: strip.metricsOf(row.label).font
            renderType: Text.NativeRendering
        }
    }

    Item {
        id: labelMask
        anchors.fill: parent
        visible: false
        layer.enabled: true
        Repeater {
            model: strip.slots
            delegate: Text {
                required property var row
                readonly property var r: { strip.frame; return strip.rectOf(row.id, false) }
                x: r ? (strip.cx + (r.x0 + r.x1) / 2 - implicitWidth / 2) : 0
                height: strip.height
                verticalAlignment: Text.AlignVCenter
                text: row.label
                color: "white"
                font: strip.metricsOf(row.label).font
                renderType: Text.NativeRendering
            }
        }
    }

    component Mark: ShaderEffect {
        property real leftEdge: 0
        property real rightEdge: 0
        PixelSnap.active: visible
        property variant source: labelMask
        property vector4d pill: Qt.vector4d(strip.cx + leftEdge, Tokens.workspaceMargin,
                                            strip.cx + rightEdge, strip.height - Tokens.workspaceMargin)
        property size size: Qt.size(width, height)
        property color fill: Theme.fg
        property color ink: Theme.bg
        fragmentShader: "qrc:/shaders/pill.frag.qsb"
    }

    Mark {
        anchors.fill: parent
        visible: strip.active !== "" && strip.placed
        opacity: 1 - handover.otherShare
        leftEdge: edges.left
        rightEdge: edges.right
    }

    Loader {
        anchors.fill: parent
        active: handover.otherShare > 0
        sourceComponent: Mark {
            readonly property var slot: { strip.frame; return strip.rectOf(handover.other, false) }
            visible: slot !== null
            opacity: handover.otherShare
            leftEdge: slot ? slot.x0 : 0
            rightEdge: slot ? slot.x1 : 0
        }
    }

    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onPositionChanged: mouse => strip.hover = strip.slotAt(mouse.x - strip.cx)
        onExited: strip.hover = ""
        onReleased: mouse => {
            if (mouse.button !== Qt.LeftButton)
                return
            const id = strip.slotAt(mouse.x - strip.cx)
            if (id !== "" && id !== strip.active)
                strip.pick(parseInt(id))
        }
    }
}
