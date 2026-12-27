pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: rise

    property real distance: 120
    readonly property real fadesFrom: 0.6
    default property alias content: holder.data
    signal risen()

    implicitWidth: holder.childrenRect.width
    implicitHeight: holder.childrenRect.height
    enabled: false

    Spring {
        id: lift
        essential: true
        feel: Feels.drift
        onValueChanged: if (value >= rise.distance - 0.5 && target === rise.distance) rise.risen()
    }
    Component.onCompleted: lift.target = distance

    Item {
        id: holder
        readonly property real way: Math.min(1, lift.value / rise.distance)
        y: Tokens.reducedMotion ? 0 : -lift.value
        opacity: way < rise.fadesFrom ? 1 : Math.max(0, (1 - way) / (1 - rise.fadesFrom))
    }
}
