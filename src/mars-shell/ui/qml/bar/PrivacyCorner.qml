pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: corner

    readonly property bool covered: !Shell.barVisible || fullscreenHere
    readonly property bool fullscreenHere: Shell.focusedOutput === output && (active.data.fullscreen & wholeScreen) !== 0
    readonly property int wholeScreen: 2
    readonly property bool wanted: button.inUse && covered && !SessionLock.held

    function has(topic: string): bool {
        return Core.catalog.indexOf(topic) >= 0
    }

    name: "privacy-corner"
    layer: LayerSurface.Overlay
    anchors: LayerSurface.AnchorTop | LayerSurface.AnchorRight
    exclusiveZone: Tokens.overlaysBar
    keyboard: LayerSurface.KeyboardNone
    implicitWidth: pill.implicitWidth + 2 * Tokens.gap
    implicitHeight: pill.implicitHeight + 2 * Tokens.gap
    shown: wanted || fade.visible

    Topic { id: captureTopic; name: corner.has("capture") ? "capture" : "" }
    Topic { id: cameraTopic; name: corner.has("camera.in_use") ? "camera.in_use" : "" }
    Topic { id: microphoneTopic; name: corner.has("audio.in_use") ? "audio.in_use" : "" }
    Topic { id: active; name: button.inUse && corner.has("hypr.active") ? "hypr.active" : "" }

    Fade {
        id: fade
        x: Tokens.gap
        y: Tokens.gap
        width: pill.implicitWidth
        height: pill.implicitHeight
        current: corner.wanted

        Glass {
            id: pill
            pill: true
            packed: true
            PrivacyButton {
                id: button
                gone: !fade.visible
                capture: captureTopic
                camera: cameraTopic
                microphone: microphoneTopic
            }
        }
    }
}
