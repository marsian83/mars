pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: edge

    property real radius: 0
    property bool lit: false
    property real centre: 0

    function follow(): void {
        if (!lit)
            return
        if (shine.visible)
            at.target = centre
        else
            at.jump(centre)
    }

    onCentreChanged: follow()
    onLitChanged: follow()

    Spring { id: at; feel: Feels.glide }
    Spring {
        id: glow
        essential: true
        feel: Feels.glide
        target: edge.lit ? Tokens.dockEdgeLightAlpha : 0
    }

    ShaderEffect {
        id: shine
        property real radius: edge.radius
        property size size: Qt.size(width, height)
        property vector4d box: Qt.vector4d(-x, 0, edge.width, edge.height)
        property color color: Theme.fg

        x: at.value - Tokens.dockEdgeLightReach
        width: 2 * Tokens.dockEdgeLightReach
        height: edge.height
        visible: glow.value > 0
        opacity: glow.value
        fragmentShader: "qrc:/shaders/edgelight.frag.qsb"
    }
}
