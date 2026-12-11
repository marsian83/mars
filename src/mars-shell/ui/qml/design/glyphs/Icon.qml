pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: icon
    property string name
    property color color: Theme.alpha(Theme.fg, Tokens.iconAlpha)
    property int size: Tokens.iconSize
    implicitWidth: size
    implicitHeight: size

    Image {
        id: image
        anchors.fill: parent
        visible: false
        source: icon.name !== "" ? "image://icon/" + encodeURIComponent(icon.name) : ""
        sourceSize: Qt.size(Math.ceil(icon.size * Shell.devicePixelRatio(icon)), Math.ceil(icon.size * Shell.devicePixelRatio(icon)))
        smooth: true
        asynchronous: false
    }
    ShaderEffect {
        anchors.fill: parent
        property var source: image
        property color tint: icon.color
        fragmentShader: "qrc:/shaders/tint.frag.qsb"
    }
}
