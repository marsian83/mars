pragma ComponentBehavior: Bound
import QtQuick

IconSwap {
    id: icon

    readonly property real share: Tokens.unit(at)
    readonly property real melted: Tokens.reducedMotion ? 0 : 4 * share * (1 - share)
    readonly property real blurMost: 1.15
    readonly property real steepMost: 10
    readonly property real cutMost: 0.25

    component Side: Item {
        id: side
        required property string mark
        SwapMark { icon: icon; visible: side.mark !== IconSwaps.spinner; text: visible ? side.mark : "" }
        Loader {
            active: side.mark === IconSwaps.spinner
            sourceComponent: SwapSpinner { icon: icon }
        }
    }

    Item {
        id: both
        x: -icon.reach / 2
        y: -icon.reach / 2
        width: icon.reach
        height: icon.reach
        Side { x: icon.reach / 2; y: icon.reach / 2; mark: icon.owner.first; opacity: 1 - icon.share }
        Side { x: icon.reach / 2; y: icon.reach / 2; mark: icon.owner.second; opacity: icon.share }
    }
    BlurredCopy {
        id: soft
        visible: false
        width: icon.reach
        height: icon.reach
        source: both
        hidesSource: melting.visible
        shrink: icon.unit * icon.density
        sigma: Math.max(0.01, icon.blurMost * icon.melted)
    }
    ShaderEffect {
        id: melting
        visible: !Tokens.reducedMotion
        x: both.x
        y: both.y
        width: icon.reach
        height: icon.reach
        property var soft: soft.texture
        property color ink: icon.ink
        property real steep: 1 + (icon.steepMost - 1) * Math.min(1, 2.5 * icon.melted)
        property real cut: 0.5 - icon.cutMost * icon.melted
        fragmentShader: "qrc:/shaders/melt.frag.qsb"
    }
}
