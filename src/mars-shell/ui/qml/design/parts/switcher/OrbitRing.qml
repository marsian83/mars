import QtQuick

ShaderEffect {
    property real thickness: Tokens.switcherOrbitLine
    property color color: Theme.alpha(Theme.fg, Tokens.switcherOrbitLineAlpha)
    property size size: Qt.size(width, height)
    fragmentShader: "qrc:/shaders/orbit.frag.qsb"
}
