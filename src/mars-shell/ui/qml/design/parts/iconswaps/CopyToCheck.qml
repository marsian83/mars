pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

IconSwap {
    id: icon

    readonly property real stacked: Tokens.unit(at * 2)
    readonly property real gone: part(at, 0.25, 0.8)

    Item {
        visible: icon.gone < 1
        x: -0.5 * icon.gone
        y: -icon.gone
        scale: 1 - 0.45 * icon.gone
        opacity: 1 - icon.gone
        transformOrigin: Item.TopLeft
        Rectangle {
            x: -5.52
            y: -7
            width: 15.02
            height: 18.03
            radius: 2
            color: "transparent"
            border.width: 2
            border.color: icon.ink
            antialiasing: true
        }
        Shape {
            x: 4 * icon.stacked
            y: 4 * icon.stacked
            opacity: 1 - icon.stacked
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeColor: icon.ink
                strokeWidth: 2
                fillColor: "transparent"
                capStyle: ShapePath.FlatCap
                startX: 4.48
                startY: -10.03
                PathLine { x: -7.52; y: -10.03 }
                PathArc { x: -8.52; y: -9.03; radiusX: 1; radiusY: 1; direction: PathArc.Counterclockwise }
                PathLine { x: -8.52; y: 5.02 }
            }
        }
    }
    DrawnCheck {
        icon: icon
        drawn: icon.part(icon.after, 0.25, 1)
        scale: 0.75 + 0.25 * icon.after
        transformOrigin: Item.TopLeft
    }
}
