pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: sizeChoice

    required property real least
    required property real most
    required property real value
    required property string name
    required property string words
    readonly property real stepBytes: Tokens.installerDiskStepBytes
    readonly property real pageBytes: Tokens.installerDiskPageBytes
    signal moved(real value)

    function clamp(bytes: real): real {
        return Math.max(least, Math.min(most, bytes))
    }
    function nudge(by: real): void {
        moved(clamp(Math.round((value + by) / stepBytes) * stepBytes))
    }

    implicitHeight: column.implicitHeight
    activeFocusOnTab: true
    Accessible.role: Accessible.Slider
    Accessible.name: sizeChoice.name
    Accessible.description: sizeChoice.words
    Keys.onPressed: event => {
        const by = event.key === Qt.Key_Right || event.key === Qt.Key_Up ? sizeChoice.stepBytes
                 : event.key === Qt.Key_Left || event.key === Qt.Key_Down ? -sizeChoice.stepBytes
                 : event.key === Qt.Key_PageUp ? sizeChoice.pageBytes
                 : event.key === Qt.Key_PageDown ? -sizeChoice.pageBytes
                 : 0
        if (by !== 0) {
            event.accepted = true
            sizeChoice.nudge(by)
        } else if (event.key === Qt.Key_Home || event.key === Qt.Key_End) {
            event.accepted = true
            sizeChoice.moved(event.key === Qt.Key_Home ? sizeChoice.least : sizeChoice.most)
        }
    }

    Column {
        id: column
        width: sizeChoice.width
        spacing: Tokens.controlGap

        Row {
            spacing: Tokens.gap
            Txt {
                role: "header"
                text: sizeChoice.name
            }
            Txt {
                role: "caption"
                num: true
                text: sizeChoice.words
            }
        }
        Slider {
            id: slider
            width: parent.width
            from: sizeChoice.least
            to: sizeChoice.most
            value: sizeChoice.value
            step: sizeChoice.stepBytes
            onMoved: bytes => sizeChoice.moved(sizeChoice.clamp(Math.round(bytes / sizeChoice.stepBytes) * sizeChoice.stepBytes))
            FocusRing {
                visible: sizeChoice.activeFocus
                around: slider
                cornerRadius: Tokens.small
            }
        }
    }
}
