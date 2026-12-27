pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: popIn

    property Item row: null
    property real start: 0.4
    property int gapMs: 16
    property var _queue: []

    function run(): void {
        if (!row)
            return
        const nudges = []
        for (const child of row.children)
            if (child && typeof child.setScale === "function" && child.lift !== undefined)
                nudges.push(child)
        for (const nudge of nudges)
            nudge.setScale(start, false, Tokens.springy(Feels.snap))
        _queue = nudges
        _timer.stop()
        _growNext()
        if (_queue.length)
            _timer.start()
    }

    function _growNext(): void {
        const nudge = _queue.shift()
        if (!nudge)
            return
        const shown = nudge.visible && nudge.Window.window !== null && nudge.Window.window.visible
        nudge.setScale(nudge.hovered ? nudge.lift : 1.0, shown, Tokens.springy(Feels.snap))
    }

    property Timer _timer: Timer {
        interval: popIn.gapMs
        repeat: true
        onTriggered: {
            popIn._growNext()
            if (!popIn._queue.length)
                stop()
        }
    }
}
