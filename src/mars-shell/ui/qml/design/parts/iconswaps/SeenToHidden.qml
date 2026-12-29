pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

Slashed {
    id: icon

    readonly property real startled: at - after

    function open(narrows: real, widens: real): real { return 1 - startled * (startled > 0 ? narrows : widens) }

    component Lid: Shape {
        id: lid
        required property int side
        required property real open
        readonly property real overlap: 0.08
        preferredRendererType: Shape.CurveRenderer
        transform: Scale { yScale: lid.side * lid.open }
        ShapePath {
            strokeColor: "transparent"
            fillColor: icon.ink
            startX: -11.03
            startY: lid.overlap
            PathLine { x: -11.03; y: 0 }
            PathCubic { control1X: -10.14; control1Y: -2.24; control2X: -8.7; control2Y: -4.04; x: -6.71; y: -5.43 }
            PathCubic { control1X: -4.71; control1Y: -6.83; control2X: -2.48; control2Y: -7.52; x: 0; y: -7.52 }
            PathCubic { control1X: 2.48; control1Y: -7.52; control2X: 4.71; control2Y: -6.83; x: 6.71; y: -5.43 }
            PathCubic { control1X: 8.7; control1Y: -4.04; control2X: 10.14; control2Y: -2.24; x: 11.03; y: 0 }
            PathLine { x: 11.03; y: lid.overlap }
            PathLine { x: 5.02; y: lid.overlap }
            PathLine { x: 5.02; y: 0 }
            PathArc { x: -5.02; y: 0; radiusX: 5.02; radiusY: 5.02; direction: PathArc.Counterclockwise }
            PathLine { x: -5.02; y: lid.overlap }
        }
    }

    from: Qt.point(-9.3, -8.9)
    to: Qt.point(8.4, 8.9)

    Item {
        y: -0.5 * icon.at
        Lid { side: 1; open: icon.open(1.1, 0.5) }
        Lid { side: -1; open: icon.open(0.7, 0.2) }
        SwapBox {
            icon: icon
            readonly property real wide: 6 * icon.open(0.15, 0.4)
            x: -wide / 2
            y: -wide / 2
            width: wide
            height: wide
            radius: wide / 2
        }
    }
}
