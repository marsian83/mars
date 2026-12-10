pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: sample

    required property var wallpaper
    property var look: null
    property real corner: Tokens.control
    property bool custom: false
    property string barShape: ""
    property bool solidBar: false

    readonly property real paneCorner: 2
    readonly property rect backWindow: Qt.rect(0.12, 0.14, 0.5, 0.52)
    readonly property rect frontWindow: Qt.rect(0.36, 0.34, 0.5, 0.52)
    readonly property rect barPanel: Qt.rect(0.48, 0.3, 0.4, 0.56)
    readonly property int markSize: 20

    WallpaperSample {
        id: backdrop
        anchors.fill: parent
        radius: sample.corner
        wallpaper: sample.wallpaper

        Item {
            anchors.fill: parent
            visible: !sample.custom && sample.barShape === ""
            GlassPane {
                behind: backdrop.picture
                area: sample.backWindow
                corner: sample.paneCorner
                look: sample.look
                focused: false
            }
            GlassPane {
                behind: backdrop.picture
                area: sample.frontWindow
                corner: sample.paneCorner
                look: sample.look
            }
        }
        Item {
            anchors.fill: parent
            visible: !sample.custom && sample.barShape !== ""
            BarShapeSample {
                anchors.fill: parent
                behind: backdrop.picture
                shape: sample.barShape
                look: sample.look
                solid: sample.solidBar
            }
            GlassPane {
                behind: backdrop.picture
                area: sample.barPanel
                corner: sample.paneCorner
                look: sample.look
            }
        }
    }
    GlassFace {
        anchors.centerIn: parent
        visible: sample.custom
        width: sample.markSize
        height: sample.markSize
        radius: sample.markSize / 2
        Glyph {
            anchors.centerIn: parent
            text: Tokens.glyphTune
            font.pixelSize: Tokens.secondary
            color: Theme.fg
        }
    }
}
