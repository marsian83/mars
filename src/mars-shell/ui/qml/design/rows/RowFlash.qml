pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: wash

    property real level: 0
    property bool settled: true

    function play(): void {
        hold.stop()
        level = Tokens.flashWash
        holdOnceShown()
    }
    function holdOnceShown(): void {
        if (level === Tokens.flashWash && settled)
            hold.restart()
    }
    function hide(): void {
        hold.stop()
        level = 0
    }

    visible: level > 0
    onLevelChanged: holdOnceShown()
    onSettledChanged: settled ? holdOnceShown() : hold.stop()
    onParentChanged: if (parent === null) hide()
    color: Theme.alpha(Theme.accent, level)
    Behavior on level { NumberAnimation { duration: Tokens.stateMs } }

    Timer {
        id: hold
        interval: Tokens.flashHoldMs
        onTriggered: wash.level = 0
    }
}
