pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: keycap

    property string text
    readonly property string glyph: Tokens.keycapGlyph(text)
    readonly property int padX: 5

    implicitWidth: content.implicitWidth + 2 * padX
    implicitHeight: label.implicitHeight
    radius: Tokens.smallCorner(height)
    color: Theme.alpha(Theme.fg, Tokens.fill)

    Row {
        id: content
        anchors.centerIn: parent
        spacing: Tokens.keycapGap
        Glyph {
            visible: keycap.glyph !== ""
            anchors.verticalCenter: parent.verticalCenter
            text: keycap.glyph
            font.pixelSize: Tokens.caption
            color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
        }
        Txt {
            id: label
            anchors.verticalCenter: parent.verticalCenter
            text: keycap.text
            mono: true
            size: Tokens.caption
            color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
        }
    }
}
