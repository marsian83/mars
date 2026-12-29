pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

IconSwap {
    id: icon

    readonly property real apart: mix(4.95, 5.05, at) + Math.max(-1, Math.min(2, speed * 0.12))

    component Arrow: Shape {
        id: arrow
        required property int side
        x: icon.apart * side
        y: -icon.apart * side
        rotation: (side > 0 ? 180 : 0) + 180 * icon.at
        transformOrigin: Item.TopLeft
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: "transparent"
            fillColor: icon.ink
            PathPolyline {
                path: [Qt.point(-2.55, 3.97), Qt.point(-3.97, 2.55), Qt.point(0.53, -1.95), Qt.point(-3.03, -1.95),
                       Qt.point(-3.03, -3.97), Qt.point(3.97, -3.97), Qt.point(3.97, 3.03), Qt.point(1.95, 3.03),
                       Qt.point(1.95, -0.53), Qt.point(-2.55, 3.97)]
            }
        }
    }

    Arrow { side: 1 }
    Arrow { side: -1 }
}
