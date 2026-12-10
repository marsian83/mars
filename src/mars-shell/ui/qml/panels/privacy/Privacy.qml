pragma ComponentBehavior: Bound
import QtQuick

Popover {
    id: privacy
    name: "privacy"
    contentReady: captureTopic.ready && (cameraTopic.ready || !tellsOfCameras) && (microphoneTopic.ready || !tellsOfMicrophones)

    readonly property bool tellsOfCameras: Core.catalog.indexOf("camera.in_use") >= 0
    readonly property bool tellsOfMicrophones: Core.catalog.indexOf("audio.in_use") >= 0
    readonly property list<var> screenApps: captureTopic.data.apps ?? []
    readonly property list<var> cameraApps: cameraTopic.data.apps ?? []
    readonly property list<var> microphoneApps: microphoneTopic.data.apps ?? []
    readonly property bool cameraOff: cameraTopic.data.off ?? false
    readonly property bool microphoneMuted: microphoneTopic.data.muted ?? false
    readonly property bool cameraListed: cameraApps.length > 0 || cameraSeen
    readonly property bool microphoneListed: microphoneApps.length > 0 || microphoneSeen
    readonly property list<var> recent: (captureTopic.data.recent ?? [])
        .concat((cameraTopic.data.recent ?? []).map(entry => Object.assign({ camera: true }, entry)))
        .concat((microphoneTopic.data.recent ?? []).map(entry => Object.assign({ microphone: true }, entry)))
        .sort((a, b) => b.at - a.at)
    property bool cameraSeen: false
    property bool microphoneSeen: false

    onCameraAppsChanged: if (isOpen && cameraApps.length > 0) cameraSeen = true
    onMicrophoneAppsChanged: if (isOpen && microphoneApps.length > 0) microphoneSeen = true
    onOpening: {
        cameraSeen = cameraApps.length > 0
        microphoneSeen = microphoneApps.length > 0
    }
    onGone: {
        cameraSeen = false
        microphoneSeen = false
    }

    Topic { id: captureTopic; name: privacy.inUse ? "capture" : "" }
    Topic { id: cameraTopic; name: privacy.inUse && privacy.tellsOfCameras ? "camera.in_use" : "" }
    Topic { id: microphoneTopic; name: privacy.inUse && privacy.tellsOfMicrophones ? "audio.in_use" : "" }

    PanelCard {
        id: card
        Column {
            width: card.contentWidth
            spacing: Tokens.groupGap

            Txt {
                visible: privacy.screenApps.length === 0 && !privacy.cameraListed && !privacy.microphoneListed
                width: parent.width
                role: "empty"
                text: "Nothing is using your camera, microphone or screen"
            }
            CameraUse {
                visible: privacy.cameraListed
                width: parent.width
                apps: privacy.cameraApps
                off: privacy.cameraOff
                panelShown: privacy.isOpen && visible
                onSettingsAsked: {
                    Core.call("settings.open", { page: "camera" }, Core.logged("privacy: open camera settings"))
                    privacy.close()
                }
            }
            MicrophoneUse {
                visible: privacy.microphoneListed
                width: parent.width
                apps: privacy.microphoneApps
                muted: privacy.microphoneMuted
            }
            Group {
                visible: privacy.screenApps.length > 0
                width: parent.width
                Repeater {
                    model: privacy.screenApps
                    InUseRow {
                        required property var modelData
                        app: modelData
                        doing: Format.inUseDoing(modelData)
                        glyph: Tokens.glyphShareScreen
                    }
                }
            }
            Txt {
                visible: privacy.recent.length > 0
                width: parent.width
                role: "header"
                text: "Recently"
            }
            Group {
                visible: privacy.recent.length > 0
                width: parent.width
                Repeater {
                    model: privacy.recent
                    SettingsRow {
                        required property var modelData
                        title: Format.inUseName(modelData)
                        iconNames: modelData.icon ? [modelData.icon] : null
                        lead: modelData.icon ? "" : modelData.camera ? Tokens.glyphCamera : modelData.microphone ? Tokens.glyphMic : Tokens.glyphShareScreen
                        sub: Format.inUseRecently(modelData)
                    }
                }
            }
        }
    }
}
