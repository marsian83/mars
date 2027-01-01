pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: cover

    property bool live: false
    property bool shownOnlyUnderDrag: false
    property string name
    property string offer: `Drop to send to ${name}`
    property alias keys: target.keys
    readonly property bool hot: target.containsDrag
    readonly property bool drawn: hot || !shownOnlyUnderDrag
    signal dropped(DragEvent drop)

    visible: live

    RoundedBox {
        visible: cover.drawn
        anchors.fill: parent
        Concentric.minimum: Tokens.control
        color: Theme.alpha(Theme.accent, cover.hot ? Tokens.dropTintHot : Tokens.dropTint)
        border.width: Tokens.dropEdge
        border.color: Theme.alpha(Theme.accent, Tokens.dropEdgeAlpha)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
    DropPill {
        visible: cover.drawn
        anchors.centerIn: parent
        widest: cover.width
        hot: cover.hot
        text: cover.hot ? cover.offer : cover.name
    }
    DropArea {
        id: target
        anchors.fill: parent
        enabled: cover.live
        onDropped: drop => cover.dropped(drop)
    }
}
