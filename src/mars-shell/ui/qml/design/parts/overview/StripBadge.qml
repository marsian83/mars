pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: badge

    required property int count
    property bool after: false
    property real strength: 1
    property bool lit: false
    property bool acts: true
    readonly property int pillHeight: 22
    readonly property int pillRoom: 18
    readonly property real quiet: 0.72
    readonly property real loud: 0.92
    readonly property real idle: 0.45

    width: 0
    height: 0
    visible: count > 0

    RoundedBox {
        anchors.centerIn: parent
        width: words.implicitWidth + badge.pillRoom
        height: badge.pillHeight
        radius: badge.pillHeight / 2
        color: Theme.alpha(Theme.fg, (badge.lit ? badge.loud : badge.acts ? badge.quiet : badge.idle) * badge.strength)
    }
    Text {
        id: words
        anchors.centerIn: parent
        text: badge.after ? badge.count + " ›" : "‹ " + badge.count
        font.family: Tokens.fontMono
        font.pixelSize: Tokens.body
        font.weight: Tokens.weight
        renderType: Text.QtRendering
        color: Theme.alpha(Theme.bg, badge.strength)
    }
}
