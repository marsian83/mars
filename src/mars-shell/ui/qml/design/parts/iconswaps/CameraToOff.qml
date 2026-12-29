pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

Slashed {
    id: icon

    from: Qt.point(-8.9, -8.9)
    to: Qt.point(8.9, 8.9)

    Item {
        x: 0.5 * icon.at
        y: 0.5 * icon.at
        Shape {
            x: Math.max(-2.5, Math.min(0.9, (icon.after - icon.at) * 6))
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeColor: "transparent"
                fillColor: icon.ink
                startX: 1
                startY: -1.51
                PathLine { x: 5.02; y: -1.51 }
                PathLine { x: 9.01; y: -5.5 }
                PathLine { x: 9.01; y: 5.5 }
                PathLine { x: 5.02; y: 1.51 }
                PathLine { x: 1; y: 1.51 }
            }
        }
        SwapBox {
            icon: icon
            x: -9.01
            y: -6.01
            width: 14.03
            height: 12.02
            radius: 1
        }
    }
}
