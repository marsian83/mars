pragma ComponentBehavior: Bound
import QtQuick

IconSwap {
    id: icon

    required property real middle
    required property int sparks
    property real spin: 0
    readonly property bool bursting: owner.atSecond && after > 0 && after < 1

    Repeater {
        model: icon.sparks
        SwapBox {
            icon: icon
            required property int index
            readonly property real angle: (index + 0.5) / icon.sparks * 2 * Math.PI - Math.PI / 2
            readonly property real away: icon.mix(8, 14.5, icon.after)
            visible: icon.bursting
            x: away * Math.cos(angle) - width / 2
            y: icon.middle + away * Math.sin(angle) - height / 2
            width: 2.6 * Math.sin(Math.PI * Tokens.unit(icon.after))
            height: width
            radius: width / 2
        }
    }
    Item {
        y: icon.middle
        rotation: icon.spin * icon.at
        scale: 1 - icon.within((icon.owner.atSecond ? 1 : -0.6) * Math.abs(icon.speed) * 0.018 + (icon.after - icon.at) * 0.2, 0.22)
        transformOrigin: Item.TopLeft
        Item {
            y: -icon.middle
            SwapMark { icon: icon; text: icon.owner.first }
        }
        Item {
            scale: Tokens.unit(icon.at)
            transformOrigin: Item.TopLeft
            SwapMark { icon: icon; text: icon.owner.second; y: above - icon.middle }
        }
    }
}
