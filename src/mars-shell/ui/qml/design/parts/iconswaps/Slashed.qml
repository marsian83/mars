pragma ComponentBehavior: Bound
import QtQuick

IconSwap {
    id: icon

    required property point from
    required property point to
    default property alias picture: whole.data

    Item {
        id: struck
        x: -icon.reach / 2
        y: -icon.reach / 2
        width: icon.reach
        height: icon.reach
        layer.enabled: true
        layer.textureSize: Qt.size(Math.ceil(icon.width * icon.density), Math.ceil(icon.height * icon.density))
        layer.effect: ShaderEffect {
            readonly property real drawn: Math.max(0, icon.at)
            property size extent: Qt.size(icon.reach, icon.reach)
            property point from: icon.from
            property point tip: Qt.point(icon.mix(icon.from.x, icon.to.x, drawn), icon.mix(icon.from.y, icon.to.y, drawn))
            property color ink: icon.ink
            fragmentShader: "qrc:/shaders/slashed.frag.qsb"
        }
        Item {
            id: whole
            x: icon.reach / 2
            y: icon.reach / 2
        }
    }
}
