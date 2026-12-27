pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: bar

    required property int count
    required property int most
    property bool quiet: false
    readonly property int barMost: 168
    readonly property int thick: 6
    readonly property int numberRoom: Tokens.textSized(44)

    spacing: Tokens.gap

    Spring { id: share; feel: Feels.glide; target: bar.most > 0 ? Tokens.unit(bar.count / bar.most) : 0 }

    Item {
        anchors.verticalCenter: parent.verticalCenter
        width: bar.barMost + bar.numberRoom
        height: number.implicitHeight
        RoundedBox {
            id: fill
            visible: bar.count > 0
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(bar.thick, bar.barMost * share.value)
            height: bar.thick
            radius: height / 2
            color: bar.quiet ? Theme.alpha(Theme.fg, Tokens.trackAlpha) : Theme.accent
            Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        }
        Txt {
            id: number
            x: fill.visible ? fill.width + Tokens.gap : 0
            anchors.verticalCenter: parent.verticalCenter
            num: true
            color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
            text: Format.number(bar.count)
        }
    }
}
