pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: arrive

    property bool end: false
    property Item anchorItem: holder
    default property alias content: holder.data
    property bool arrived: false
    readonly property real natural: holder.childrenRect.height
    readonly property real from: Tokens.reducedMotion ? 1 : 0.4
    readonly property real drawnScale: arrived ? 1 : from + (1 - from) * Math.max(0, share)
    readonly property real share: room.target > 0 ? Math.max(0, room.value / room.target) : 0

    implicitWidth: holder.childrenRect.width
    implicitHeight: arrived || Tokens.reducedMotion ? natural : Math.max(0, Math.round(room.value))
    enabled: arrived

    onNaturalChanged: if (!arrived) room.target = natural
    Component.onCompleted: room.target = natural

    Spring {
        id: room
        feel: Tokens.reducedMotion ? Feels.fade : Tokens.springy(Feels.arrive)
        onSettled: arrive.arrived = true
    }
    property CardFollows follows: CardFollows { item: arrive; moving: room.running }

    Item {
        id: holder
        width: arrive.width
        height: arrive.natural
        y: arrive.arrived ? 0 : arrive.height - arrive.natural
        opacity: arrive.arrived ? 1 : Math.min(1, arrive.share * 2)
        transform: Scale {
            readonly property rect anchorBox: arrive.anchorItem.mapToItem(holder, 0, 0, arrive.anchorItem.width, arrive.anchorItem.height)
            origin.x: arrive.end ? anchorBox.x + anchorBox.width : anchorBox.x
            origin.y: arrive.natural
            xScale: arrive.drawnScale
            yScale: arrive.drawnScale
        }
    }
}
