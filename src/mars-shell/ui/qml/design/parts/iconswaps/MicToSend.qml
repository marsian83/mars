pragma ComponentBehavior: Bound
import QtQuick

IconSwap {
    id: icon

    MicPlane {
        icon: icon
        turned: icon.at
        folded: icon.after
        speed: icon.speed
    }
}
