pragma ComponentBehavior: Bound
import QtQuick

IconSwap {
    id: icon

    readonly property real half: mix(7, 6, at)
    readonly property real stretch: Math.min(0.16, Math.abs(speed) * 0.012)

    Item {
        transform: [
            Scale { xScale: 1 + icon.stretch; yScale: 1 - icon.stretch },
            Rotation { angle: 90 * icon.after }
        ]
        SwapBox {
            icon: icon
            x: -icon.half
            y: -icon.half
            width: 2 * icon.half
            height: 2 * icon.half
            radius: Math.max(0, icon.mix(7, 0, icon.at))
        }
    }
}
