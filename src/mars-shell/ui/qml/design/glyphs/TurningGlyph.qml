pragma ComponentBehavior: Bound
import QtQuick

SwapGlyph {
    id: turner

    property bool turning: false
    property bool spun: false
    readonly property bool mapped: OnScreen.shown

    renderType: spun ? Text.QtRendering : Text.NativeRendering

    RotationAnimator on rotation {
        from: 0
        to: 360
        duration: Tokens.spinMs
        loops: Animation.Infinite
        alwaysRunToEnd: true
        running: turner.turning && turner.mapped
        onStarted: turner.spun = true
        onStopped: turner.spun = false
    }
}
