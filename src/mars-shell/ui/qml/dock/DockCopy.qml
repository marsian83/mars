pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: copy

    required property DockDrag drag
    required property real told
    required property size bounds
    readonly property bool onScreen: x + width / 2 >= 0 && x + width / 2 < bounds.width && y + height / 2 >= 0 && y + height / 2 < bounds.height
    readonly property bool still: face.still
    readonly property int pillRise: pill.height + Tokens.gap

    width: Tokens.dockIcon
    height: Tokens.dockIcon

    DockIcon {
        id: face
        anchors.fill: parent
        icon: copy.drag.app?.icon ?? ""
        windows: copy.drag.app?.windows ?? []
        pointed: copy.drag.held
    }
    DropPill {
        id: pill
        x: Math.max(Tokens.gap - copy.x, Math.min(copy.bounds.width - Tokens.gap - width - copy.x, (copy.width - width) / 2))
        y: side.value
        text: "Open here"
        opacity: copy.told
        visible: opacity > 0 && copy.onScreen
    }
    Spring {
        id: side
        feel: Feels.glide
        target: copy.y < copy.pillRise + Tokens.gap ? copy.height + Tokens.gap : -copy.pillRise
    }
}
