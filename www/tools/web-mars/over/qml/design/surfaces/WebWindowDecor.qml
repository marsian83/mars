pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: decor

    required property Item frame
    required property Item backdrop
    readonly property real radius: Tokens.window

    parent: frame.parent
    x: frame.x
    y: frame.y
    width: frame.width
    height: frame.height
    z: frame.z - 0.5
    visible: frame.visible && frame.parent !== null
    opacity: frame.opacity
    scale: frame.scale
    transformOrigin: Item.Center

    readonly property Component rounder: Component {
        ShaderEffect {
            property size size: Qt.size(decor.width, decor.height)
            property real radius: decor.radius
            fragmentShader: "qrc:/shaders/round.frag.qsb"
        }
    }

    Shadow {
        card: decor
        radius: decor.radius
    }

    Item {
        id: glass
        anchors.fill: parent
        layer.enabled: true
        layer.effect: decor.rounder
        BlurredCopy {
            source: decor.backdrop
            hidesSource: false
            sigma: 28
            shrink: 0.2
            x: -decor.x - (decor.parent ? decor.parent.x : 0)
            y: -decor.y
            width: decor.backdrop.width
            height: decor.backdrop.height
        }
    }

    Component.onCompleted: {
        frame.layer.enabled = true
        frame.layer.effect = rounder
    }
}
