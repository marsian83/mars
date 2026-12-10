pragma ComponentBehavior: Bound
import QtQuick

Lift {
    id: notice

    required property bool camera
    required property bool microphone
    required property bool screen
    property bool microphoneMuted: false
    property string refused: ""
    readonly property real inkAlpha: 0.86
    readonly property InUseShown shown: InUseShown {
        camera: notice.camera
        microphone: notice.microphone
        screen: notice.screen
    }
    signal cameraTurnedOff()
    signal microphoneMuteAsked()

    component Kind: Glyph {
        anchors.verticalCenter: parent.verticalCenter
    }
    component Ask: Button {
        anchors.verticalCenter: parent.verticalCenter
        activeFocusOnTab: false
        rounded: true
        filled: true
        ink: "white"
    }

    visible: parent.opacity > 0
    width: line.implicitWidth
    height: line.implicitHeight

    Row {
        id: line
        spacing: Tokens.controlGap
        Kind {
            visible: notice.shown.cameraShown
            text: Tokens.glyphCamera
            color: Tokens.inUseCamera
        }
        Kind {
            visible: notice.shown.microphoneShown
            text: Tokens.glyphMic
            color: Tokens.inUseMicrophone
        }
        Kind {
            visible: notice.shown.screenShown
            text: Tokens.glyphShareScreen
            color: Tokens.inUseScreen
        }
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            text: notice.refused === "camera" && notice.camera ? "The camera couldn’t be turned off"
                : notice.refused === "microphone" && notice.microphone ? "The microphone couldn’t be muted"
                : Format.inUseKinds(notice.shown.cameraShown, notice.shown.microphoneShown, notice.shown.screenShown)
            color: Theme.alpha("white", notice.inkAlpha)
        }
        Ask {
            objectName: "lock.camera_off"
            visible: notice.shown.cameraShown
            text: "Turn Camera Off"
            onClicked: notice.cameraTurnedOff()
        }
        Ask {
            objectName: "lock.microphone_mute"
            visible: notice.shown.microphoneShown && !notice.microphoneMuted
            text: "Mute Microphone"
            onClicked: notice.microphoneMuteAsked()
        }
    }
}
