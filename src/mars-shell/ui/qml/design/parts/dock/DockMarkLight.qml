pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: markLight

    required property real light
    readonly property real spread: 0.7
    readonly property int reach: 10

    opacity: light
    visible: light > 0

    Glow {
        anchors.fill: parent
        anchors.margins: -markLight.reach
        box: Qt.rect(markLight.reach, markLight.reach, markLight.width, markLight.height)
        radius: markLight.height / 2
        layers: [[Theme.alpha(Theme.accent, 0.8), 0, 0, 1, 8]]
    }
    RoundedBox {
        anchors.fill: parent
        radius: height / 2
        color: Tokens.dockMarkLight
        transform: Scale {
            origin.x: markLight.width / 2
            xScale: Tokens.reducedMotion ? 1 : 1 + markLight.spread * markLight.light
        }
    }
}
