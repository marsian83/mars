pragma ComponentBehavior: Bound
import QtQuick

ShaderEffect {
    required property Image source
    readonly property color tileTop: Tokens.appIconTileTop
    readonly property color tileBottom: Tokens.appIconTileBottom
    readonly property color lightInk: Tokens.appIconLightInk
    readonly property color darkInk: Tokens.appIconDarkInk
    readonly property color sunInk: Theme.accent
    visible: source.status === Image.Ready
    fragmentShader: "qrc:/shaders/appicon.frag.qsb"
}
