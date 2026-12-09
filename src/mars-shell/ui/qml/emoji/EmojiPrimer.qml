pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: primer

    required property Emoji panel
    property bool priming: false
    property bool primed: false
    property bool opening: false
    readonly property int settleMs: 150
    readonly property int startMs: 50
    readonly property real cardOpacity: 0.004

    function arm(): void {
        if (primed)
            return
        primed = true
        start.restart()
    }
    function prime(): void {
        if (panel.isOpen || priming)
            return
        priming = true
        opening = true
        panel.open([])
        opening = false
    }

    readonly property Timer start: Timer { interval: primer.startMs; onTriggered: primer.prime() }
    readonly property Timer end: Timer {
        interval: primer.settleMs
        onTriggered: if (primer.priming)
            primer.panel.close()
    }
    readonly property Connections shownFully: Connections {
        target: primer.panel.presence
        function onShownFullyChanged() {
            if (primer.priming && primer.panel.presence.shownFully)
                primer.end.restart()
        }
    }
}
