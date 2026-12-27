pragma ComponentBehavior: Bound
import QtQuick

ShaderEffect {
    id: wash

    property real strength: 1
    property real time: Shell.now()
    property color green: Theme.green
    property color teal: Theme.teal
    property color deep: Theme.accentDim
    property color red: Theme.red
    property color purple: Theme.purple
    property color yellow: Theme.yellow
    readonly property int driftEveryMs: 40

    opacity: strength
    visible: strength > 0.002
    fragmentShader: "qrc:/shaders/wash.frag.qsb"

    FrameTicker {
        running: wash.OnScreen.decorates
        interval: wash.driftEveryMs
        onTick: wash.time = Shell.now()
    }
}
