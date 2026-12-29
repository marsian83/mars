pragma ComponentBehavior: Bound
import QtQuick

Slashed {
    id: icon

    from: Qt.point(-8.4, -7.9)
    to: Qt.point(8.4, 8.9)

    Item {
        rotation: icon.within(icon.speed * 1.5, 14)
        transformOrigin: Item.TopLeft
        SwapMark { icon: icon; text: icon.owner.first }
    }
}
