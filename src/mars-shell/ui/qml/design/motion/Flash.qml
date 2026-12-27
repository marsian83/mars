import QtQuick

RoundedBox {
    id: flash

    property int holdMs: Tokens.flashHoldMs

    function again(): void { life.restart() }

    opacity: 0

    SequentialAnimation {
        id: life
        running: true
        onFinished: flash.destroy()
        NumberAnimation { target: flash; property: "opacity"; to: 1; duration: Tokens.stateMs }
        PauseAnimation { duration: flash.holdMs }
        NumberAnimation { target: flash; property: "opacity"; to: 0; duration: Tokens.stateMs }
    }
}
