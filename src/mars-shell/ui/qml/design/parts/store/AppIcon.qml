pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: appIcon

    property url source
    property string glyph
    property int size: rowSize
    property color ink: Theme.fg
    readonly property int rowSize: Tokens.storeRowIcon
    readonly property real tileCorner: 0.22
    readonly property real glyphShare: 0.5
    readonly property bool missing: source.toString() === "" || picture.status === Image.Error

    implicitWidth: size
    implicitHeight: size

    RoundedBox {
        anchors.fill: parent
        visible: appIcon.missing
        radius: Math.round(appIcon.size * appIcon.tileCorner)
        color: Theme.alpha(appIcon.ink, Tokens.fill)

        Glyph {
            anchors.centerIn: parent
            text: appIcon.glyph !== "" ? appIcon.glyph : Tokens.glyphApps
            font.pixelSize: Math.round(appIcon.size * appIcon.glyphShare)
            color: Theme.alpha(appIcon.ink, Tokens.secondaryAlpha)
        }
    }

    Image {
        id: picture
        anchors.fill: parent
        visible: status === Image.Ready
        source: appIcon.source
        sourceSize: Qt.size(Math.ceil(appIcon.size * Shell.devicePixelRatio(appIcon)), Math.ceil(appIcon.size * Shell.devicePixelRatio(appIcon)))
        fillMode: Image.PreserveAspectFit
        smooth: true
        asynchronous: true
    }
}
