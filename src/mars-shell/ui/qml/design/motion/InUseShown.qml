pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: shown

    required property bool camera
    required property bool microphone
    required property bool screen
    readonly property bool any: camera || microphone || screen
    property bool cameraShown: false
    property bool microphoneShown: false
    property bool screenShown: false

    function follow(): void {
        if (!any)
            return
        cameraShown = camera
        microphoneShown = microphone
        screenShown = screen
    }

    function forget(): void {
        if (any)
            return
        cameraShown = false
        microphoneShown = false
        screenShown = false
    }

    onCameraChanged: follow()
    onMicrophoneChanged: follow()
    onScreenChanged: follow()
    Component.onCompleted: follow()
}
