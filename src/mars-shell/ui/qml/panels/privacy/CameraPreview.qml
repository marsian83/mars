pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: preview

    property alias source: feed.source

    implicitHeight: Math.round(width / Tokens.cameraAspect)

    DarkStage {
        anchors.fill: parent
        Concentric.minimum: Tokens.control
        takesPresses: false
    }
    VideoFeed {
        id: feed
        anchors.fill: parent
        fill: true
        Concentric.minimum: Tokens.control
        radius: Concentric.largest
    }
}
