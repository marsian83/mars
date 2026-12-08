pragma ComponentBehavior: Bound
import QtQuick

Appear {
    id: toast

    property string text
    readonly property int padX: 18
    readonly property int padY: 10

    function say(words: string, ms: int): void {
        text = words
        shown = true
        hold.interval = ms
        hold.restart()
    }

    origin: Qt.point(0.5, 0)
    lift: -Tokens.lensLift

    Glass {
        pill: true
        packed: true
        blurred: false
        ground: 1
        Txt {
            text: toast.text
            leftPadding: toast.padX
            rightPadding: toast.padX
            topPadding: toast.padY
            bottomPadding: toast.padY
        }
    }

    Timer {
        id: hold
        onTriggered: toast.shown = false
    }
}
