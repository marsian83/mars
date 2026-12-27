pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: bar

    property real used: 0
    property real marked: 0
    property bool low: false
    readonly property color markColor: low ? Theme.yellow : Theme.accent
    readonly property color usedColor: low ? Theme.red : Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
    readonly property real thick: 14
    readonly property real least: 4
    readonly property real gap: 2
    readonly property real markWidth: marked > 0 ? Math.max(least, width * Tokens.unit(marked)) : 0
    readonly property real usedWidth: Math.max(used > 0 ? least : 0, width * Tokens.unit(used))

    implicitHeight: thick

    Spring { id: end; feel: Feels.glide; target: bar.usedWidth }
    Spring { id: start; feel: Feels.glide; target: Math.max(0, bar.usedWidth - bar.markWidth) }

    RoundedBox {
        anchors.fill: parent
        radius: height / 2
        color: Theme.alpha(Theme.fg, Tokens.trackAlpha)
    }
    RoundedBox {
        readonly property bool alone: bar.markWidth === 0
        width: Math.max(0, start.value - (alone ? 0 : bar.gap))
        height: parent.height
        topLeftRadius: height / 2
        bottomLeftRadius: height / 2
        topRightRadius: alone ? height / 2 : 0
        bottomRightRadius: alone ? height / 2 : 0
        color: bar.usedColor
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
    RoundedBox {
        x: start.value
        width: Math.max(0, end.value - start.value)
        height: parent.height
        visible: bar.markWidth > 0
        topRightRadius: height / 2
        bottomRightRadius: height / 2
        color: bar.markColor
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
}
