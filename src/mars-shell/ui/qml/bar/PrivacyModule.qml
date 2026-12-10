pragma ComponentBehavior: Bound
import QtQuick

Reveal {
    id: reveal

    required property Topic capture
    required property Topic camera
    required property Topic microphone
    readonly property alias module: button

    open: button.inUse
    keepRoom: false

    PrivacyButton {
        id: button
        iconShown: reveal.revealed
        gone: reveal.share === 0
        capture: reveal.capture
        camera: reveal.camera
        microphone: reveal.microphone
    }
}
