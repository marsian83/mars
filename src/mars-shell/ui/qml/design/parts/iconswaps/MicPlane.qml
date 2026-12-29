pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

Item {
    id: plane

    required property IconSwap icon
    property real turned: 1
    property real folded: 1
    property real speed: 0
    readonly property real stretch: Math.min(0.16, Math.abs(speed) * 0.012)
    readonly property real swallowed: Tokens.unit(folded * 1.12)
    readonly property real headBack: icon.mix(-9.5, 1.5, swallowed)
    readonly property real headFront: icon.mix(2.5, 4.2, swallowed)

    component Wing: Shape {
        id: wing
        required property int side
        preferredRendererType: Shape.CurveRenderer
        function way(from: real, to: real): real { return plane.icon.mix(from, to, plane.folded) }
        transform: Scale { yScale: wing.side }
        ShapePath {
            strokeColor: "transparent"
            fillColor: plane.icon.ink
            startX: wing.way(-0.5, -10.5)
            startY: wing.way(-7, -9)
            PathCubic {
                control1X: wing.way(2.98, -4.55)
                control1Y: wing.way(-7, -6.45)
                control2X: wing.way(5.93, 1.4)
                control2Y: wing.way(-4.44, -3.9)
                x: wing.way(6.43, 7.35)
                y: wing.way(-1, -1.35)
            }
            PathLine { x: wing.way(9.5, 10.5); y: wing.way(-1, 0) }
            PathLine { x: wing.way(9.5, 10.5); y: 0.08 }
            PathLine { x: 4.5; y: 0.08 }
            PathCubic {
                control1X: wing.way(4.5, -0.5)
                control1Y: wing.way(-2.76, -0.67)
                control2X: wing.way(2.26, -5.5)
                control2Y: wing.way(-5, -1.33)
                x: wing.way(-0.5, -10.5)
                y: wing.way(-5, -2)
            }
        }
    }

    transform: [
        Scale { xScale: 1 + plane.stretch; yScale: 1 - plane.stretch },
        Translate { x: Math.max(-1.5, Math.min(2.4, plane.speed * 0.16)) },
        Rotation { angle: 90 * (1 - plane.turned) }
    ]

    Wing { side: 1 }
    Wing { side: -1 }
    SwapBox {
        icon: plane.icon
        visible: plane.swallowed < 1
        x: plane.headBack
        y: -height / 2
        width: plane.headFront - plane.headBack
        height: 6 * (1 - plane.swallowed)
        radius: height / 2
    }
}
