pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

IconSwap {
    id: icon

    readonly property real point: mix(2.65, -2.65, at)
    readonly property real ends: mix(-2.65, 2.65, after)

    Shape {
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: icon.ink
            strokeWidth: 2
            fillColor: "transparent"
            capStyle: ShapePath.FlatCap
            joinStyle: ShapePath.MiterJoin
            startX: -5.3
            startY: icon.ends
            PathLine { x: 0; y: icon.point }
            PathLine { x: 5.3; y: icon.ends }
        }
    }
}
