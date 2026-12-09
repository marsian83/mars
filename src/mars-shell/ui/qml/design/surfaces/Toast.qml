pragma ComponentBehavior: Bound
import QtQuick

Appear {
    id: toast

    property string text
    default property alias actions: line.data

    origin: Qt.point(0.5, 1)
    lift: Tokens.saveBarLift

    function offer(words: string): void {
        text = words
        shown = true
        dismissal.restart()
    }
    function dismiss(): void {
        shown = false
        dismissal.stop()
    }

    Timer { id: dismissal; interval: Tokens.noticeMs; onTriggered: toast.shown = false }

    Glass {
        pill: true
        packed: true
        padded: true

        Row {
            id: line
            spacing: Tokens.controlGap
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                text: toast.text
            }
        }
    }
}
