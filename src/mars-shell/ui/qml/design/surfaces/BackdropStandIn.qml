pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: standIn

    required property Item behind
    required property rect seen
    required property real corner
    required property var look
    required property real ground

    readonly property real blurMostShare: 0.02
    readonly property real blurShrink: 0.25
    readonly property real darkenStrength: 0.7
    readonly property real blur: standIn.look ? (standIn.look.blur ?? 0) / 100 : 0
    readonly property bool blurs: standIn.blur > 0 && standIn.ground < 1

    ShaderEffectSource {
        id: seenBehind
        width: standIn.width
        height: standIn.height
        sourceItem: standIn.blurs ? standIn.behind : null
        sourceRect: standIn.seen
        textureSize: Qt.size(Math.max(1, Math.round(standIn.width)), Math.max(1, Math.round(standIn.height)))
        smooth: true
    }
    BlurredCopy {
        id: blurredBehind
        visible: false
        width: standIn.width
        height: standIn.height
        source: seenBehind
        sigma: standIn.blur * standIn.blurMostShare * standIn.behind.width
        shrink: standIn.blurShrink
    }
    ShaderEffect {
        anchors.fill: parent
        visible: standIn.blurs
        property size size: Qt.size(width, height)
        property real radius: standIn.corner
        property var source: blurredBehind.texture
        fragmentShader: "qrc:/shaders/round.frag.qsb"
    }
    RoundedBox {
        anchors.fill: parent
        radius: standIn.corner
        color: Qt.rgba(0, 0, 0, standIn.look ? (standIn.look.darken ?? 0) / 100 * standIn.darkenStrength : 0)
    }
}
