pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: strip

    property var people: []
    property int count: 0
    property string last
    property bool unread: false
    property real maxWidth: Infinity
    signal opened()

    readonly property int padX: 5
    readonly property int padY: 3
    readonly property int dot: 7
    readonly property string countWords: `${count} ${count === 1 ? "reply" : "replies"}`

    implicitWidth: line.implicitWidth + 2 * padX
    implicitHeight: line.implicitHeight + 2 * padY
    width: Math.min(implicitWidth, maxWidth)

    Tint {
        anchors.fill: parent
        radius: Tokens.small
        level: hover.hovered ? Tokens.hoverBare : 0
        firm: tap.pressed ? Tokens.selected : 0
    }
    Row {
        id: line
        x: strip.padX
        y: strip.padY
        spacing: Tokens.controlGap
        FaceRow {
            people: strip.people
        }
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            role: "strong"
            num: true
            size: Tokens.secondary
            color: Theme.accent
            text: strip.countWords
        }
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, strip.maxWidth - 2 * strip.padX - x - (unreadDot.visible ? unreadDot.width + line.spacing : 0))
            visible: strip.last !== ""
            role: "caption"
            num: true
            elide: Text.ElideRight
            text: strip.last
        }
        RoundedBox {
            id: unreadDot
            visible: strip.unread
            anchors.verticalCenter: parent.verticalCenter
            width: strip.dot
            height: strip.dot
            radius: strip.dot / 2
            color: Theme.accent
        }
    }
    TipHover {
        id: hover
        text: "Open the replies"
    }
    TapHandler {
        id: tap
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: strip.opened()
    }
}
