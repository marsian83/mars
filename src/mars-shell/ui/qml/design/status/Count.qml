pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: count
    property int value: 0
    property string mark: ""
    property bool quiet: false
    property bool accent: false
    property bool dot: false
    readonly property int dotSize: 10
    readonly property string label: mark !== "" ? mark : value < 1000 ? String(value) : "999+"
    readonly property color ground: quiet ? Theme.alpha(Theme.fg, Tokens.trackAlpha) : accent ? Theme.accent : Theme.fg
    implicitWidth: dot ? dotSize : Math.max(8, digits.implicitWidth) + 10
    implicitHeight: dot ? dotSize : Tokens.countHeight
    radius: Tokens.pillCorner(height)
    color: ground
    Txt {
        id: digits
        visible: !count.dot
        anchors.centerIn: parent
        text: count.label
        num: true
        size: Tokens.caption
        font.weight: count.mark !== "" ? Font.Bold : Font.DemiBold
        color: count.quiet ? Theme.alpha(Theme.fg, Tokens.secondaryAlpha) : Theme.bg
    }
}
