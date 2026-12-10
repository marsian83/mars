pragma ComponentBehavior: Bound
import QtQuick

Lift {
    id: notice

    required property bool camera
    required property bool screen
    property bool cameraShown: false
    property bool screenShown: false
    property bool refused: false
    readonly property real inkAlpha: 0.86
    signal cameraTurnedOff()

    function follow(): void {
        if (!camera && !screen)
            return
        cameraShown = camera
        screenShown = screen
    }

    onCameraChanged: follow()
    onScreenChanged: follow()
    Component.onCompleted: follow()
    visible: parent.opacity > 0
    width: line.implicitWidth
    height: line.implicitHeight

    Row {
        id: line
        spacing: Tokens.controlGap
        Glyph {
            visible: notice.cameraShown
            anchors.verticalCenter: parent.verticalCenter
            text: Tokens.glyphCamera
            color: Tokens.inUseCamera
        }
        Glyph {
            visible: notice.screenShown
            anchors.verticalCenter: parent.verticalCenter
            text: Tokens.glyphShareScreen
            color: Tokens.inUseScreen
        }
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            text: notice.refused && notice.camera ? "The camera couldn’t be turned off"
                : notice.cameraShown && notice.screenShown ? "Camera and screen in use"
                : notice.cameraShown ? "Camera in use" : "Screen in use"
            color: Theme.alpha("white", notice.inkAlpha)
        }
        Button {
            objectName: "lock.camera_off"
            visible: notice.cameraShown
            anchors.verticalCenter: parent.verticalCenter
            activeFocusOnTab: false
            rounded: true
            filled: true
            ink: "white"
            text: "Turn Camera Off"
            onClicked: notice.cameraTurnedOff()
        }
    }
}
