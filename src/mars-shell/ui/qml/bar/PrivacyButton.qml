pragma ComponentBehavior: Bound
import QtQuick

BarModule {
    id: button

    required property Topic capture
    required property Topic camera
    required property Topic microphone
    readonly property list<var> screenApps: capture.data.apps ?? []
    readonly property list<var> cameraApps: camera.data.apps ?? []
    readonly property list<var> microphoneApps: microphone.data.apps ?? []
    readonly property bool inUse: shown.any
    property bool gone: false
    readonly property InUseShown shown: InUseShown {
        camera: button.cameraApps.length > 0
        microphone: button.microphoneApps.length > 0
        screen: button.screenApps.length > 0
    }

    onGoneChanged: if (gone) shown.forget()

    objectName: "privacy.button"
    status: false
    icon: Component {
        PrivacyGlyphs {
            camera: button.shown.cameraShown
            microphone: button.shown.microphoneShown
            screen: button.shown.screenShown
        }
    }
    tooltip: [Format.inUseSentence(cameraApps, Format.cameraDoing, "camera"),
              Format.inUseSentence(microphoneApps, Format.microphoneDoing, "microphone"),
              Format.inUseSentence(screenApps, Format.inUseDoing, "screen")].filter(line => line !== "").join("\n")
    leftClick: () => Shell.dispatch("toggle", "privacy")
}
