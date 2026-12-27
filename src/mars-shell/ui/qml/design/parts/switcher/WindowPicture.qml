pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: picture

    required property LiveCapture capture
    required property var window
    property WindowStill still: null
    property real radius: Tokens.switcherPictureCorner
    property bool showsIcon: true
    property bool solid: false
    readonly property bool live: window !== null && capture.framed.includes(window.stable_id)
    readonly property bool taken: still?.taken ?? false
    readonly property bool drawn: live || taken

    RoundedBox {
        anchors.fill: parent
        visible: picture.solid || !picture.drawn
        radius: picture.radius
        color: Theme.mix(Theme.bg, Theme.fg, Tokens.fill)

        AppIcon {
            anchors.centerIn: parent
            visible: picture.showsIcon && !picture.drawn
            size: Math.min(Tokens.dockIcon, picture.width / 2, picture.height / 2)
            names: picture.window?.icon ? [picture.window.icon] : null
        }
    }
    ShaderEffect {
        anchors.fill: parent
        visible: picture.taken && !picture.live
        property var source: picture.still
        property size size: Qt.size(width, height)
        property real radius: picture.radius
        fragmentShader: "qrc:/shaders/round.frag.qsb"
    }
    LivePicture {
        anchors.fill: parent
        visible: picture.live
        capture: picture.capture
        key: picture.window?.stable_id ?? ""
        radius: picture.radius
    }
}
