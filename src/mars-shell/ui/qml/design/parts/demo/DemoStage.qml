pragma ComponentBehavior: Bound
import QtQuick
import QtCore

Item {
    id: stage

    default property alias scene: view.data
    property real zoom: 1
    property point zoomOrigin: Qt.point(0, 0)

    readonly property url wallpaper: StandardPaths.writableLocation(StandardPaths.ConfigLocation) + "/mars/theme/wallpaper"
    readonly property real dpr: Window.window ? Window.window.devicePixelRatio : 1
    readonly property bool mapped: OnScreen.shown

    width: Tokens.demoWidth
    height: Tokens.demoHeight

    RoundedLayer {
        anchors.fill: parent

        Item {
            id: view
            anchors.fill: parent
            transform: Scale {
                origin.x: stage.zoomOrigin.x
                origin.y: stage.zoomOrigin.y
                xScale: stage.zoom
                yScale: stage.zoom
            }
            Image {
                anchors.fill: parent
                source: stage.mapped ? stage.wallpaper : ""
                sourceSize: Qt.size(Math.ceil(width * stage.dpr), Math.ceil(height * stage.dpr))
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                cache: false
            }
        }
    }
    RingEdge {
        anchors.fill: parent
        Concentric.minimum: Tokens.control
        radius: Concentric.largest
        color: Theme.alpha(Theme.fg, Tokens.divider)
    }
}
