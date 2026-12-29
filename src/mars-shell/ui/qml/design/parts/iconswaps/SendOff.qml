pragma ComponentBehavior: Bound
import QtQuick

IconSwap {
    id: icon

    readonly property real rise: Math.max(0, (after - 0.3) / 0.7)

    MicPlane {
        icon: icon
        x: icon.at * icon.at * 26
        opacity: 1 - icon.part(icon.at, 0.45, 0.85)
        visible: opacity > 0
    }
    MicPlane {
        icon: icon
        turned: 0
        folded: 0
        y: (1 - icon.rise) * 20
        opacity: Tokens.unit(icon.rise * 1.6)
    }
}
