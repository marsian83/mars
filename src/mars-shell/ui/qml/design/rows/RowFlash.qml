pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: wash

    property real level: 0

    function play(): void {
        level = Tokens.flashWash
        hold.restart()
    }
    function hide(): void {
        hold.stop()
        level = 0
    }

    visible: level > 0
    onParentChanged: if (parent === null) hide()
    color: Theme.alpha(Theme.accent, level)
    Behavior on level { NumberAnimation { duration: Tokens.stateMs } }

    Timer {
        id: hold
        interval: Tokens.flashHoldMs
        onTriggered: wash.level = 0
    }
}
