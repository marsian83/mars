pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

Shape {
    id: box

    required property IconSwap icon
    property real radius: 0

    preferredRendererType: Shape.CurveRenderer
    ShapePath {
        strokeColor: "transparent"
        fillColor: box.icon.ink
        PathRectangle { width: box.width; height: box.height; radius: box.radius }
    }
}
