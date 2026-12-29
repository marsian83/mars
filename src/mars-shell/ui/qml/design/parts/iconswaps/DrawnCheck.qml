pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

Shape {
    id: check

    required property IconSwap icon
    property real drawn: 1
    readonly property real cornerAt: 0.297
    readonly property real down: icon.part(drawn, 0, cornerAt)
    readonly property real up: icon.part(drawn, cornerAt, 1)

    visible: drawn > 0
    opacity: icon.part(icon.at, 0.3, 0.7)
    preferredRendererType: Shape.CurveRenderer
    ShapePath {
        strokeColor: check.icon.ink
        strokeWidth: 2
        fillColor: "transparent"
        capStyle: ShapePath.FlatCap
        joinStyle: ShapePath.MiterJoin
        startX: -8.04
        startY: 0.53
        PathLine { x: check.icon.mix(-8.04, -3.26, check.down); y: check.icon.mix(0.53, 5.31, check.down) }
        PathLine { x: check.icon.mix(-3.26, 8.06, check.up); y: check.icon.mix(5.31, -6.01, check.up) }
    }
}
