pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: flash

    readonly property real passed: sweep.value
    readonly property real iconCorner: 0.45
    readonly property real swellMost: 0.1
    readonly property real swellLean: 0.78
    readonly property real landingFrom: 0.47
    readonly property real landedBy: 0.8
    readonly property real swell: Tokens.reducedMotion ? 1 : 1 + swellMost * Math.sin(Math.PI * Math.pow(passed, swellLean))
    readonly property real landed: eased(landingFrom, landedBy) * (1 - eased(landedBy, 1))
    signal over()

    function eased(from: real, to: real): real {
        const share = Tokens.unit((passed - from) / (to - from))
        return share * share * (3 - 2 * share)
    }

    Spring {
        id: sweep
        essential: true
        feel: Feels.sweep
        precision: 0.004
        value: 0
        target: 1
        onSettled: flash.over()
    }

    ShaderEffect {
        readonly property real passed: flash.passed
        readonly property real sheen: Tokens.reducedMotion ? 0 : 1
        readonly property real icon: flash.width
        readonly property real reach: Tokens.dockFlashReach
        readonly property real radius: flash.width * flash.iconCorner
        readonly property color accent: Theme.accent
        readonly property color light: Tokens.dockFlashLight

        anchors.fill: parent
        anchors.margins: -reach
        fragmentShader: "qrc:/shaders/dockflash.frag.qsb"
    }
}
