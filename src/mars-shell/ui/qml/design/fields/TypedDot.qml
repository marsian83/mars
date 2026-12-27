pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: typedDot

    required property real size
    readonly property real popFrom: Tokens.reducedMotion ? 1 : 0.4

    width: size
    height: size
    radius: size / 2
    scale: pop.value

    Spring {
        id: pop
        feel: Feels.pop
        value: typedDot.popFrom
        target: 1
    }
}
