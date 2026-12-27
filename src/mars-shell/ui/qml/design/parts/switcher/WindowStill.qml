pragma ComponentBehavior: Bound
import QtQuick

ShaderEffectSource {
    id: still

    required property LiveCapture capture
    required property var window
    property bool asked: false
    property bool taken: false
    readonly property real shrink: Math.min(1, Tokens.switcherStillPx / Math.max(window.w, window.h, 1))
    readonly property size pixels: Qt.size(Math.max(1, Math.round(window.w * shrink)), Math.max(1, Math.round(window.h * shrink)))

    signal took()

    function take(): void {
        if (asked)
            return
        asked = true
        scheduleUpdate()
    }

    sourceItem: asked || taken ? picture : null
    hideSource: true
    live: false
    mipmap: true
    smooth: true
    textureSize: pixels
    onScheduledUpdateCompleted: {
        if (!asked)
            return
        asked = false
        taken = true
        took()
    }

    LivePicture {
        id: picture
        width: still.pixels.width / Shell.devicePixelRatio(still)
        height: still.pixels.height / Shell.devicePixelRatio(still)
        capture: still.capture
        key: still.taken && !still.asked ? "" : still.window.stable_id
    }
}
