pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: dot

    property bool chosen: false
    readonly property real natural: 18
    readonly property real side: Math.min(width, height)
    readonly property real ringWidth: 1.5
    readonly property real ringAlpha: 0.45
    readonly property real centreShare: 0.5

    implicitWidth: natural
    implicitHeight: natural

    onChosenChanged: fill.target = chosen ? 1 : 0
    Component.onCompleted: fill.jump(chosen ? 1 : 0)

    Spring {
        id: fill
        feel: Feels.snap
    }

    RoundedBox {
        anchors.centerIn: parent
        width: dot.side - dot.ringWidth
        height: width
        radius: width / 2
        color: "transparent"
        border.width: dot.ringWidth
        border.color: Theme.mix(Theme.alpha(Theme.fg, dot.ringAlpha), Theme.accent, Tokens.unit(fill.value))
    }
    RoundedBox {
        visible: fill.value > 0.001
        anchors.centerIn: parent
        width: dot.side * dot.centreShare * Math.max(0, fill.value)
        height: width
        radius: width / 2
        color: Theme.accent
    }
}
