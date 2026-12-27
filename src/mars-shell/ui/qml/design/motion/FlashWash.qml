pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: wash

    property bool showing: false
    property real value: 0

    function ask(): void {
        _leave()
        showing = true
        gone.restart()
    }
    function begin(): void {
        if (!showing || fade.running)
            return
        fade.start()
        gone.restart()
    }
    function _leave(): void {
        fade.stop()
        gone.stop()
        showing = false
        value = 0
    }

    property SequentialAnimation fade: SequentialAnimation {
        NumberAnimation { target: wash; property: "value"; to: Tokens.screenFlashAlpha; duration: Tokens.screenFlashArriveMs }
        NumberAnimation { target: wash; property: "value"; to: 0; duration: Tokens.screenFlashLeaveMs }
        onFinished: wash._leave()
    }
    property Timer gone: Timer { interval: Tokens.screenFlashGoneMs; onTriggered: wash._leave() }
}
