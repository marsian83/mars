pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: face

    required property bool current
    default property alias content: holder.data
    readonly property real sigma: 12
    readonly property real away: Tokens.reducedMotion ? 1 : 0.97
    readonly property bool moving: shown.value > 0.001 && shown.value < 0.999

    visible: shown.value > 0.001
    enabled: current

    Spring { id: shown; feel: Feels.fade; target: face.current ? 1 : 0 }
    Spring {
        id: size
        feel: face.current ? Tokens.springy(Feels.enter) : Feels.leave
        target: face.current ? 1 : face.away
    }
    Component.onCompleted: {
        shown.jump(shown.target)
        size.jump(size.target)
    }

    Item {
        id: holder
        anchors.fill: parent
        opacity: shown.value * shown.value
        scale: size.value
    }
    BlurredCopy {
        anchors.fill: parent
        visible: face.moving
        source: holder
        hidesSource: false
        sigma: face.sigma
        opacity: 2 * shown.value * (1 - shown.value)
        scale: size.value
    }
}
