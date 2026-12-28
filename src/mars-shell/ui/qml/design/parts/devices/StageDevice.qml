pragma ComponentBehavior: Bound
import QtQuick

StageTile {
    id: device

    required property string name
    property string status
    property bool connected: false
    property bool looking: false
    property bool ringing: false
    property var screen: null
    property var face: null
    readonly property real restScale: 0.92

    Accessible.role: Accessible.RadioButton
    Accessible.name: device.name
    Accessible.description: device.status
    Accessible.checked: device.chosen

    Spring {
        id: size
        feel: Feels.enter
        target: device.chosen ? 1 : device.restScale
    }
    Spring {
        id: reach
        feel: Feels.fade
        target: device.connected ? 1 : Tokens.outOfReachAlpha
    }

    picture: Item {
        anchors.fill: parent
        scale: size.value
        transformOrigin: Item.Bottom
        LookRings {
            x: outline.drawn.x
            y: outline.drawn.y
            width: outline.drawn.width
            height: outline.drawn.height
            corners: outline.corners
            running: device.looking || device.ringing
        }
        DeviceOutline {
            id: outline
            anchors.fill: parent
            screen: device.screen
            face: device.face
            opacity: reach.value

            SequentialAnimation {
                running: device.ringing && !Tokens.reducedMotion && outline.OnScreen.shown
                loops: Animation.Infinite
                onRunningChanged: if (!running) outline.rotation = 0

                SequentialAnimation {
                    loops: Tokens.buzzSwings
                    RotationAnimator { target: outline; from: 0; to: -Tokens.buzzTilt; duration: Tokens.buzzStepMs }
                    RotationAnimator { target: outline; from: -Tokens.buzzTilt; to: Tokens.buzzTilt; duration: 2 * Tokens.buzzStepMs }
                    RotationAnimator { target: outline; from: Tokens.buzzTilt; to: 0; duration: Tokens.buzzStepMs }
                }
                PauseAnimation { duration: Tokens.buzzRestMs }
            }
        }
    }
    words: [
        Txt {
            width: parent?.width ?? 0
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            role: "name"
            text: device.name
        },
        Txt {
            width: parent?.width ?? 0
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            role: "sub"
            text: device.status
        }
    ]
}
