pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: chip
    property string glyph
    property string picture
    property string tint: ""
    property string text
    property bool error: false
    property string tip
    readonly property int padX: 8
    readonly property int glyphGap: 5
    readonly property real groundAlpha: 0.07
    readonly property real errorGroundAlpha: 0.16
    readonly property real textAlpha: 0.75
    readonly property int pictureSize: 14
    readonly property real glyphRoom: pictured.status === Image.Ready ? pictureSize + glyphGap
                                    : mark.visible ? mark.implicitWidth + glyphGap : 0
    implicitWidth: glyphRoom + words.implicitWidth + 2 * padX
    implicitHeight: Tokens.chipHeight
    radius: Tokens.pillCorner(height)
    color: error ? Theme.alpha(Theme.red, errorGroundAlpha) : Theme.alpha(Theme.fg, groundAlpha)

    AccountPicture {
        id: pictured
        x: chip.padX
        anchors.verticalCenter: parent.verticalCenter
        size: chip.pictureSize
        picture: chip.picture
    }
    Glyph {
        id: mark
        visible: chip.glyph !== "" && pictured.status !== Image.Ready
        x: chip.padX
        anchors.verticalCenter: parent.verticalCenter
        text: chip.glyph
        font.pixelSize: Tokens.caption
        color: chip.tint !== "" ? Theme.role(chip.tint) : Theme.fg
    }
    Txt {
        id: words
        x: chip.padX + chip.glyphRoom
        width: Math.min(implicitWidth, chip.width - x - chip.padX)
        anchors.verticalCenter: parent.verticalCenter
        text: chip.text
        size: Tokens.caption
        font.weight: Font.DemiBold
        elide: Text.ElideRight
        color: chip.error ? Theme.red : Theme.alpha(Theme.fg, chip.textAlpha)
    }
    TipHover {
        id: tipHover
        text: chip.tip
    }
}
