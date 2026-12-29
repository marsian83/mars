pragma ComponentBehavior: Bound
import QtQuick

IconSwap {
    id: icon

    readonly property real sunk: part(at, 0, 0.6)

    Item {
        visible: icon.sunk < 1
        y: 3 * icon.sunk
        scale: 1 - 0.5 * icon.sunk
        opacity: 1 - icon.sunk
        transformOrigin: Item.TopLeft
        SwapMark { icon: icon; text: icon.owner.first }
    }
    DrawnCheck {
        icon: icon
        drawn: icon.part(icon.after, 0.25, 1)
        scale: 0.75 + 0.25 * icon.after
        transformOrigin: Item.TopLeft
    }
}
