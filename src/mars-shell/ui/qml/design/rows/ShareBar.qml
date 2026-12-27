pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: share

    property string label
    property real level: 0
    readonly property real thick: 4
    readonly property real barGap: 6
    readonly property real percent: 100

    spacing: barGap

    Spring { id: fill; essential: true; feel: Feels.glide; target: Tokens.unit(share.level) }

    Item {
        width: share.width
        height: name.implicitHeight
        Txt {
            id: name
            width: parent.width - amount.implicitWidth - Tokens.controlGap
            role: "sub"
            elide: Text.ElideRight
            text: share.label
        }
        Txt {
            id: amount
            anchors.right: parent.right
            role: "meta"
            num: true
            color: Theme.fg
            text: `${Math.round(Tokens.unit(share.level) * share.percent)}%`
        }
    }
    LevelBar {
        width: share.width
        thick: share.thick
        color: Theme.accent
        value: fill.value
    }
}
