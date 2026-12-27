pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: loader

    property bool small: false
    property color color: Theme.fg
    property color failedColor: Theme.red
    readonly property real dot: small ? 2.6 : 4.5
    readonly property real spacing: small ? 8 : 15
    readonly property real hop: small ? 4 : 11
    readonly property real period: 1.1
    readonly property real stagger: 0.14
    readonly property real up: 0.17
    readonly property real markSize: 30
    readonly property real restingAlpha: 0.4
    readonly property real line: 3.25
    property bool hopping: true
    property bool ok: true
    property real t: 0
    readonly property color ink: ok ? color : failedColor

    implicitWidth: small ? Math.floor(spacing * 2 + dot * 2 + 6) : Math.floor(15 * 2 + 4.5 * 2 + 8)
    implicitHeight: small ? Math.floor(dot * 2 + hop + 6) : Math.floor(markSize + 11 + 8)

    function reset(): void {
        hopping = true
        ok = true
        t = 0
        spread.jump(1)
        mark.jump(0)
        pop.jump(1)
        h0.jump(0); h1.jump(0); h2.jump(0)
        ticker.running = true
    }

    function finish(success: bool): void {
        if (!hopping)
            return
        hopping = false
        ok = success
        h0.target = 0; h1.target = 0; h2.target = 0
        spread.target = 0
        ticker.running = true
    }

    readonly property bool finished: !hopping

    Spring { id: h0; essential: true; feel: Tokens.springy(Feels.pop) }
    Spring { id: h1; essential: true; feel: Tokens.springy(Feels.pop) }
    Spring { id: h2; essential: true; feel: Tokens.springy(Feels.pop) }
    Spring { id: spread; feel: Feels.glide; target: 1 }
    Spring { id: mark; essential: true; feel: Feels.glide; target: 0; onValueChanged: canvas.requestPaint() }
    Spring { id: pop; feel: Tokens.springy(Feels.pop); target: 1 }

    FrameTicker {
        id: ticker
        running: loader.visible
        onTick: dt => {
            if (loader.hopping) {
                loader.t += dt
                const hs = [h0, h1, h2]
                for (let i = 0; i < 3; ++i) {
                    let phase = (loader.t - i * loader.stagger) % loader.period
                    if (phase < 0)
                        phase += loader.period
                    hs[i].target = phase < loader.up ? -loader.hop : 0
                }
            } else if (spread.value < 0.25 && mark.target === 0) {
                mark.target = 1
                pop.jump(0.55)
                pop.target = 1
            } else if (!loader.hopping && !h0.running && !h1.running && !h2.running && !spread.running
                       && !mark.running && !pop.running && mark.target === 1) {
                running = false
            }
        }
    }

    readonly property real cx: width / 2
    readonly property real cy: height / 2 + hop / 2
    readonly property real dotsAlpha: Math.max(0, 1 - mark.value * 1.6)

    Repeater {
        model: 3
        delegate: RoundedBox {
            required property int index
            readonly property Spring s: index === 0 ? h0 : index === 1 ? h1 : h2
            readonly property real turn: -s.value / loader.hop
            readonly property real lift: Tokens.reducedMotion ? 0 : turn
            readonly property real glow: Tokens.reducedMotion && loader.hopping ? loader.restingAlpha + (1 - loader.restingAlpha) * turn : 1
            readonly property real r: loader.dot * (1 + 0.12 * lift) * (0.6 + 0.4 * loader.dotsAlpha)
            visible: loader.dotsAlpha > 0
            x: loader.cx + (index - 1) * loader.spacing * spread.value - r
            y: loader.cy + (Tokens.reducedMotion ? 0 : s.value) - r
            width: 2 * r
            height: 2 * r
            radius: r
            color: Theme.alpha(loader.ink, loader.dotsAlpha * glow)
        }
    }

    Canvas {
        id: canvas
        anchors.fill: parent
        visible: mark.value > 0.01
        transform: Scale {
            origin.x: loader.cx
            origin.y: loader.height / 2
            xScale: pop.value
            yScale: pop.value
        }
        onPaint: {
            const c = getContext("2d")
            c.reset()
            const p = Math.min(1, mark.value)
            if (p <= 0.01)
                return
            c.translate(loader.cx, loader.height / 2)
            c.strokeStyle = loader.ink
            c.fillStyle = loader.ink
            c.lineWidth = loader.line
            c.lineCap = "round"
            c.lineJoin = "round"
            const s = loader.markSize
            const partial = (pts, f) => {
                const lens = []
                let total = 0
                for (let i = 1; i < pts.length; ++i) {
                    const l = Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1])
                    lens.push(l)
                    total += l
                }
                let left = total * Math.max(0, Math.min(1, f))
                c.beginPath()
                c.moveTo(pts[0][0], pts[0][1])
                for (let i = 1; i < pts.length; ++i) {
                    const n = lens[i - 1]
                    if (left >= n) {
                        c.lineTo(pts[i][0], pts[i][1])
                        left -= n
                        continue
                    }
                    const k = n ? left / n : 0
                    c.lineTo(pts[i - 1][0] + (pts[i][0] - pts[i - 1][0]) * k, pts[i - 1][1] + (pts[i][1] - pts[i - 1][1]) * k)
                    break
                }
                c.stroke()
            }
            if (loader.ok) {
                partial([[-0.36 * s, 0.02 * s], [-0.11 * s, 0.27 * s], [0.38 * s, -0.25 * s]], p)
                return
            }
            partial([[0, -0.42 * s], [0, 0.12 * s]], Math.min(1, p / 0.75))
            if (p > 0.75) {
                c.beginPath()
                c.arc(0, 0.38 * s, loader.line * 0.62 * Math.min(1, (p - 0.75) / 0.2), 0, 2 * Math.PI)
                c.fill()
            }
        }
    }
}
