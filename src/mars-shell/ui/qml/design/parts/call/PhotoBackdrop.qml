pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: backdrop

    property string picture
    Concentric.minimum: Tokens.control
    property real corner: Concentric.largest
    readonly property real dimAlpha: 0.5
    readonly property real photoScale: 1.2

    Item {
        id: photo
        anchors.fill: parent
        visible: false
        Image {
            anchors.centerIn: parent
            width: parent.width * backdrop.photoScale
            height: parent.height * backdrop.photoScale
            source: Shell.fileUrl(backdrop.picture)
            sourceSize: Qt.size(Tokens.backdropPhotoPx, Tokens.backdropPhotoPx)
            fillMode: Image.PreserveAspectCrop
            smooth: true
            asynchronous: true
        }
    }
    ShaderEffectSource {
        id: drawn
        anchors.fill: parent
        sourceItem: photo
        visible: false
    }
    ShaderEffect {
        anchors.fill: parent
        visible: backdrop.picture !== ""
        property var source: drawn
        property size size: Qt.size(backdrop.width, backdrop.height)
        property real radius: backdrop.corner
        fragmentShader: "qrc:/shaders/round.frag.qsb"
    }
    RoundedBox {
        anchors.fill: parent
        radius: backdrop.corner
        color: Qt.rgba(0, 0, 0, backdrop.dimAlpha)
    }
}
