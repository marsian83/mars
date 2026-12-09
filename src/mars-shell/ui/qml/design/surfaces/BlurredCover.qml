pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: cover

    required property Item behind
    default property alias content: entrance.content
    readonly property bool moving: entrance.moving || ground.moving
    readonly property bool covering: visible && ground.shownFully && !ground.leaving

    function enter(): void {
        ground.enter()
        entrance.enter()
    }
    function leave(): void {
        ground.leave(null)
        entrance.leave(null)
    }

    Presence {
        id: ground
        anchors.fill: parent
        shrink: 1
        cache: false
        BlurredGround {
            width: cover.width
            height: cover.height
            source: cover.visible ? cover.behind : null
            hidesSource: cover.covering
            solid: false
        }
    }
    Presence {
        id: entrance
        anchors.fill: parent
    }
}
