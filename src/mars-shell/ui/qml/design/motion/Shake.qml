pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: shake

    property real kick: Tokens.shakeKick
    property Item around: null
    property real corner: 0
    property Flash redEdge: null
    readonly property real offset: wobble.value

    function play(): void {
        if (Tokens.reducedMotion) {
            markRefused()
            return
        }
        wobble.jump(0)
        wobble.speed = kick
    }
    function markRefused(): void {
        if (redEdge)
            redEdge.again()
        else if (around)
            redEdge = edgeMaker.createObject(around) as Flash
    }

    Spring { id: wobble; feel: Tokens.springy(Feels.wobble) }

    Component {
        id: edgeMaker
        Flash {
            anchors.fill: parent
            radius: shake.corner
            color: "transparent"
            border.width: Tokens.focusRingWidth
            border.color: Theme.red
        }
    }
}
