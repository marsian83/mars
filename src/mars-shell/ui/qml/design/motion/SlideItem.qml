pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: slot

    property bool present: true
    property real wide: natural
    property real spacing: 0
    property real itemsBefore: 0
    property real startsAt: 0
    default property alias content: holder.data
    readonly property bool moving: across.running || room.running
    readonly property real natural: Math.max(1, holder.childrenRect.width)
    readonly property real share: Math.max(0, room.value)
    readonly property real leading: startsAt + spacing * share * Math.min(1, itemsBefore)
    readonly property real trailing: leading + share * across.value

    x: leading - (Tokens.reducedMotion ? 0 : (1 - share) * across.value / 2)
    width: natural
    height: holder.childrenRect.height
    transformOrigin: Item.TopLeft
    scale: across.value / natural
    opacity: shown.value
    visible: shown.value > 0.001
    enabled: present

    Spring { id: across; feel: Tokens.springy(Feels.fit); target: slot.wide }
    Spring { id: room; feel: Tokens.springy(Feels.fit); target: slot.present ? 1 : 0 }
    Spring { id: shown; feel: Feels.fade; target: slot.present ? 1 : 0 }

    Item {
        x: -slot.natural
        width: 3 * slot.natural
        height: slot.height
        layer.enabled: slot.moving && slot.visible
        layer.smooth: true

        Item {
            id: holder
            x: slot.natural
            width: slot.natural
            height: slot.height
        }
    }
}
