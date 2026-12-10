pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: round
    property url source
    property real radius: Concentric.largest
    property int fillMode: Image.PreserveAspectCrop
    property bool natural: false
    property bool animated: false
    property bool playing: false
    property bool asynchronous: true
    property size sourceSize: round.natural ? Qt.size(0, 0) : Qt.size(Math.ceil(round.width * Shell.devicePixelRatio(round)), Math.ceil(round.height * Shell.devicePixelRatio(round)))
    readonly property int status: animated ? moving.status : image.status

    Concentric.minimum: Tokens.small
    implicitWidth: natural && image.status === Image.Ready ? image.implicitWidth : 0
    implicitHeight: natural && image.status === Image.Ready ? image.implicitHeight : 0

    Image {
        id: image
        anchors.fill: parent
        source: round.animated ? "" : round.source
        fillMode: round.fillMode
        sourceSize: round.sourceSize
        smooth: true
        mipmap: true
        asynchronous: round.asynchronous
    }
    AnimatedImage {
        id: moving
        anchors.fill: parent
        source: round.animated ? round.source : ""
        fillMode: round.fillMode
        playing: round.playing
        smooth: true
        asynchronous: true
    }
    ShaderEffectSource {
        id: drawn
        anchors.fill: parent
        sourceItem: round.animated ? moving : image
        hideSource: true
        visible: false
    }
    ShaderEffect {
        anchors.fill: parent
        visible: round.status === Image.Ready
        property var source: drawn
        property size size: Qt.size(round.width, round.height)
        property real radius: round.radius
        fragmentShader: "qrc:/shaders/round.frag.qsb"
    }
}
