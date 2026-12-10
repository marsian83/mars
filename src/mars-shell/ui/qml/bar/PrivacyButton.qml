pragma ComponentBehavior: Bound
import QtQuick

BarModule {
    id: button

    required property Topic capture
    required property Topic camera
    readonly property list<var> screenApps: capture.data.apps ?? []
    readonly property list<var> cameraApps: camera.data.apps ?? []
    readonly property bool inUse: screenApps.length > 0 || cameraApps.length > 0
    property bool gone: false
    property bool cameraShown: false
    property bool screenShown: false

    function follow(): void {
        if (!inUse)
            return
        cameraShown = cameraApps.length > 0
        screenShown = screenApps.length > 0
    }

    function forget(): void {
        if (!gone || inUse)
            return
        cameraShown = false
        screenShown = false
    }

    onGoneChanged: forget()
    onScreenAppsChanged: follow()
    onCameraAppsChanged: follow()
    Component.onCompleted: follow()

    objectName: "privacy.button"
    status: false
    icon: Component {
        PrivacyGlyphs {
            camera: button.cameraShown
            screen: button.screenShown
        }
    }
    tooltip: [Format.inUseSentence(cameraApps, Format.cameraDoing, "camera"), Format.inUseSentence(screenApps, Format.inUseDoing, "screen")].filter(line => line !== "").join("\n")
    leftClick: () => Shell.dispatch("toggle", "privacy")
}
