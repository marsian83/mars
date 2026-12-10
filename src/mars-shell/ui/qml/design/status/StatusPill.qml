pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: pill

    property string text

    readonly property int padX: 8
    readonly property real groundAlpha: 0.07

    implicitWidth: words.implicitWidth + 2 * padX
    implicitHeight: Tokens.chipHeight
    radius: Tokens.pillCorner(height)
    color: Theme.alpha(Theme.fg, groundAlpha)
    Accessible.role: Accessible.StaticText
    Accessible.name: pill.text

    Txt {
        id: words
        anchors.centerIn: parent
        text: pill.text
        size: Tokens.caption
        font.weight: Font.DemiBold
        color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
    }
}
