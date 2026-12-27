pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: bars

    required property real clock
    required property real workingAmount
    required property real armedAmount
    required property real alpha
    required property real rowHeight
    required property real ripplePeriod
    readonly property int count: 13
    readonly property real barWidth: 3
    readonly property real pitch: 6
    readonly property real gap: 3
    readonly property real span: count * barWidth + (count - 1) * gap
    readonly property real dot: 3
    readonly property real tallest: 22
    readonly property real breathPeriod: 2.4
    readonly property real slotSeconds: 0.065
    readonly property int staleSlots: 2
    readonly property bool drawn: alpha > 0.01
    property real scroll: 0
    property var slots: ({})
    property var list: []

    function clear(): void {
        slots = ({})
        scroll = 0
    }

    function listen(dt: real, level: real): void {
        scroll += dt
        const n = Math.floor(scroll / slotSeconds)
        const s = slots
        s[n] = Math.max(s[n] ?? 0, level)
        for (const k in s)
            if (Number(k) < n - count - staleSlots)
                delete s[k]
    }

    function hue(x: real): color {
        const stops = [Theme.accent, Theme.teal, Theme.purple]
        x = Tokens.unit(x) * 2
        const k = Math.min(1, Math.floor(x))
        return Theme.mix(stops[k], stops[k + 1], x - k)
    }

    function paint(): void {
        const t = clock, w = workingAmount < 0 ? 0 : Math.min(1, workingAmount), a0 = Tokens.unit(armedAmount)
        const fade = Tokens.unit(alpha)
        const breath = 0.5 + 0.14 * Math.sin(t * 2 * Math.PI / breathPeriod)
        const now = scroll / slotSeconds, slid = now % 1
        const right = span - barWidth
        const out = []
        for (let back = 0; back <= count; ++back) {
            const lvl = slots[Math.floor(now) - back] ?? 0
            const bx = right - (back + slid) * pitch
            const edge = Tokens.unit(bx / pitch + 1)
            if (edge <= 0)
                continue
            const i = bx / pitch
            const wave = Math.pow(Math.max(0, Math.sin(t * 2 * Math.PI / ripplePeriod - i * 0.55)), 2)
            let ht = dot + (tallest - dot) * lvl
            ht += (dot + 6 * wave - ht) * w
            let a = breath + (1 - breath) * Tokens.unit(lvl * 2.5)
            a += (0.45 + 0.55 * wave - a) * w
            a *= (1 - 0.6 * a0) * fade * edge
            let tint = 0.15 + 0.7 * Tokens.unit(lvl * 2)
            tint += (wave - tint) * w
            out.push({ x: bx, h: ht, a: a, c: Theme.mix(Theme.fg, hue(bx / span), tint * (1 - a0)) })
        }
        list = out
    }

    Repeater {
        model: bars.list
        RoundedBox {
            required property var modelData
            x: modelData.x
            y: (bars.rowHeight - modelData.h) / 2
            width: bars.barWidth
            height: modelData.h
            radius: bars.barWidth / 2
            color: Theme.alpha(modelData.c, modelData.a)
            visible: bars.drawn
        }
    }
}
