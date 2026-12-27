pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: picture

    required property string app
    required property size windowSize
    property real corner: 5

    RoundedLayer {
        anchors.fill: parent
        radius: picture.corner
        color: Theme.bg

        DemoApp {
            width: picture.windowSize.width
            height: picture.windowSize.height
            scale: picture.width / picture.windowSize.width
            transformOrigin: Item.TopLeft
            app: picture.app
        }
    }
    RingEdge {
        anchors.fill: parent
        radius: picture.corner
        color: Theme.alpha(Theme.fg, Tokens.demoEdgeAlpha)
    }
}
