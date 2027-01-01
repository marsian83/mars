pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: map

    property var tiles: []
    readonly property real tile: 128
    readonly property real pinSize: 30
    readonly property real pinLift: 26
    readonly property real creditSize: 9
    readonly property real creditPadX: 4
    readonly property real creditMargin: 3
    readonly property real creditRadius: Tokens.small
    readonly property real creditInk: 0.7
    readonly property real creditGround: 0.65

    clip: true

    Rectangle {
        anchors.fill: parent
        color: Theme.alpha(Theme.fg, Tokens.fill)
    }
    Repeater {
        model: map.tiles
        delegate: Image {
            required property var modelData
            x: modelData.x
            y: modelData.y
            width: map.tile
            height: map.tile
            source: Shell.fileUrl(modelData.path)
            asynchronous: true
            smooth: true
        }
    }
    Glyph {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.verticalCenter: parent.verticalCenter
        anchors.verticalCenterOffset: -map.pinLift / 2
        text: Tokens.glyphLocation
        color: Theme.accent
        font.pixelSize: map.pinSize
    }
    RoundedBox {
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: map.creditMargin
        width: credit.implicitWidth + 2 * map.creditPadX
        height: credit.implicitHeight
        radius: map.creditRadius
        color: Qt.rgba(1, 1, 1, map.creditGround)
        Text {
            id: credit
            anchors.centerIn: parent
            text: "© OpenStreetMap contributors"
            color: Qt.rgba(0, 0, 0, map.creditInk)
            font.family: Tokens.fontText
            font.pixelSize: map.creditSize
            renderType: Text.NativeRendering
        }
    }
}
