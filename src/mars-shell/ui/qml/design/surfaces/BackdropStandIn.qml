pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: standIn

    required property Item behind
    required property rect seen
    required property real corner
    required property var look
    required property real ground

    readonly property real blurMostShrink: 8
    readonly property real darkenStrength: 0.7
    readonly property real blur: standIn.look ? (standIn.look.blur ?? 0) / 100 : 0
    readonly property real shrink: 1 + standIn.blur * (standIn.blurMostShrink - 1)

    ShaderEffectSource {
        id: seenBehind
        visible: false
        sourceItem: standIn.behind
        sourceRect: standIn.seen
        textureSize: Qt.size(Math.max(1, Math.round(standIn.width / standIn.shrink)),
                             Math.max(1, Math.round(standIn.height / standIn.shrink)))
        smooth: true
    }
    ShaderEffect {
        anchors.fill: parent
        visible: standIn.blur > 0 && standIn.ground < 1
        property size size: Qt.size(width, height)
        property real radius: standIn.corner
        property var source: seenBehind
        fragmentShader: "qrc:/shaders/round.frag.qsb"
    }
    RoundedBox {
        anchors.fill: parent
        radius: standIn.corner
        color: Qt.rgba(0, 0, 0, standIn.look ? (standIn.look.darken ?? 0) / 100 * standIn.darkenStrength : 0)
    }
}
