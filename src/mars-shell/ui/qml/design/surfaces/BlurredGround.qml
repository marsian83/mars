pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: ground

    required property Item source
    property bool hidesSource: false
    property bool solid: true

    readonly property real groundAlpha: 0.72
    readonly property real blurSigma: 16
    readonly property real blurShrink: 0.125

    Rectangle {
        anchors.fill: parent
        visible: ground.solid
        color: "black"
    }
    BlurredCopy {
        width: ground.width
        height: ground.height
        visible: ground.source !== null
        source: ground.source
        hidesSource: ground.hidesSource
        sigma: ground.blurSigma
        shrink: ground.blurShrink
    }
    Rectangle {
        anchors.fill: parent
        color: Qt.rgba(0, 0, 0, ground.groundAlpha)
    }
}
