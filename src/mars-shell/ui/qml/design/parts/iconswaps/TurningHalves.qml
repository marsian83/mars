pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

IconSwap {
    id: icon

    required property list<point> open
    readonly property list<point> shut: [Qt.point(-5.5, -7), Qt.point(5.5, 0), Qt.point(5.5, 0.06), Qt.point(-5.5, 0.06)]

    component Half: Shape {
        id: half
        required property int side
        preferredRendererType: Shape.CurveRenderer
        function corner(index: int): point {
            return Qt.point(icon.mix(icon.shut[index].x, icon.open[index].x, icon.at),
                            icon.mix(icon.shut[index].y, icon.open[index].y, icon.at) * side)
        }
        ShapePath {
            strokeColor: "transparent"
            fillColor: icon.ink
            PathPolyline { path: [half.corner(0), half.corner(1), half.corner(2), half.corner(3), half.corner(0)] }
        }
    }

    Item {
        rotation: 90 * icon.after
        scale: 1 - Math.min(0.13, Math.abs(icon.speed) * 0.0096)
        transformOrigin: Item.TopLeft
        Half { side: 1 }
        Half { side: -1 }
    }
}
