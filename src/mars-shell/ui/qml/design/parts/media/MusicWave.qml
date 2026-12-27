pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: wave

    property var levels: []
    property bool active: false
    property real played: 0
    property color color: Theme.fg
    property int lineY: 25

    readonly property int bands: 5
    readonly property int riseRoom: 20
    readonly property real quietLift: 0.65
    readonly property real hillAlpha: 0.7
    readonly property real growShare: 0.3
    readonly property real reachShare: 0.4
    readonly property var shadeSteps: [[0, 0], [-0.04, 0.1], [0.04, -0.06]]
    readonly property real span: width * Tokens.unit(played)
    readonly property real loudest: Math.max(band0.value, band1.value, band2.value, band3.value, band4.value)
    readonly property bool flat: loudest < 1e-3
    property real time: 0

    function heard(band: int): real {
        return active && !Tokens.reducedMotion && levels.length === bands ? Math.pow(Tokens.unit(levels[band]), quietLift) : 0
    }
    function shade(step: int): color {
        const s = shadeSteps[step]
        const c = wave.color
        return Qt.hsla((c.hslHue + s[0] + 1) % 1, c.hslSaturation, Tokens.unit(c.hslLightness + s[1]), hillAlpha)
    }

    Envelope { id: band0; feel: Feels.voice; target: wave.heard(0) }
    Envelope { id: band1; feel: Feels.voice; target: wave.heard(1) }
    Envelope { id: band2; feel: Feels.voice; target: wave.heard(2) }
    Envelope { id: band3; feel: Feels.voice; target: wave.heard(3) }
    Envelope { id: band4; feel: Feels.voice; target: wave.heard(4) }

    FrameTicker {
        running: !wave.flat
        onTick: wave.time = Clock.monotonic()
    }

    ShaderEffect {
        anchors.fill: parent
        visible: !wave.flat && wave.span >= 2
        property size size: Qt.size(width, height)
        property real lineY: wave.lineY
        property real span: wave.span
        property real reach: Math.max(wave.span, wave.width * wave.reachShare)
        property real rise: wave.riseRoom * Math.min(1, wave.span / Math.max(1, wave.width * wave.growShare))
        property real time: wave.time
        property vector4d levels: Qt.vector4d(band0.value, band1.value, band2.value, band3.value)
        property real lastLevel: band4.value
        property color color1: wave.shade(0)
        property color color2: wave.shade(1)
        property color color3: wave.shade(2)
        fragmentShader: "qrc:/shaders/hills.frag.qsb"
    }
}
