pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: pill

    property string text
    property bool hot: true
    property real widest: Infinity

    implicitWidth: Math.min(widest, words.implicitWidth + 2 * Tokens.dropPillPadX)
    implicitHeight: words.implicitHeight + 2 * Tokens.dropPillPadY
    radius: height / 2
    color: hot ? Theme.accent : Theme.alpha(Theme.bg, Tokens.stickyAlpha)

    Txt {
        id: words
        anchors.centerIn: parent
        width: Math.min(implicitWidth, pill.widest - 2 * Tokens.dropPillPadX)
        elide: Text.ElideRight
        role: "strong"
        color: pill.hot ? Theme.bg : Theme.fg
        text: pill.text
    }
}
