pragma ComponentBehavior: Bound
import QtQuick

IconSwap {
    id: icon

    readonly property real uncurled: Math.max(0, 1 - 1.15 * at)

    Item {
        visible: icon.uncurled > 0
        rotation: 120 * icon.at
        scale: icon.uncurled
        transformOrigin: Item.TopLeft
        SwapMark { icon: icon; text: icon.owner.first }
    }
    SwapSpinner {
        icon: icon
        curled: Tokens.unit(icon.after)
    }
}
