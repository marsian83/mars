pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: stills

    required property ListModel windows
    property var waiting: []
    property var taking: []
    property var watched: []
    property string live: ""
    property string wanted: ""
    property bool started: false
    readonly property alias capture: liveCapture
    readonly property real barelyThere: 1 / 255

    width: 1
    height: 1
    opacity: barelyThere

    function stillOf(at: int): WindowStill {
        return each.itemAt(at) as WindowStill
    }

    function stillNamed(id: string): WindowStill {
        for (let i = 0; i < each.count; ++i)
            if (stillOf(i)?.window.stable_id === id)
                return stillOf(i)
        return null
    }

    function begin(): void {
        const ids = []
        for (let i = 0; i < windows.count; ++i)
            if (!windows.get(i).minimized && windows.get(i).stable_id !== "")
                ids.push(windows.get(i).stable_id)
        waiting = ids
        if (ids.length === 0)
            return
        liveCapture.start("")
    }

    function end(): void {
        rest.stop()
        overdue.stop()
        liveCapture.stop()
        waiting = []
        taking = []
        watched = []
        live = ""
        wanted = ""
        started = false
    }

    function follow(address: string): void {
        let picked = ""
        for (let i = 0; i < windows.count; ++i)
            if (windows.get(i).address === address && !windows.get(i).minimized)
                picked = windows.get(i).stable_id
        const first = !started
        if (!liveCapture.running || (!first && picked === wanted))
            return
        started = true
        wanted = picked
        if (first)
            showLive()
        else
            rest.restart()
    }

    function showLive(): void {
        if (live === wanted) {
            takeNext()
            return
        }
        const before = live
        live = wanted
        if (before !== "")
            take([before])
        if (live !== "") {
            waiting = waiting.filter(id => id !== live)
            take([live])
        }
        takeNext()
    }

    function take(ids: var): void {
        const fresh = ids.filter(id => !taking.includes(id))
        if (fresh.length === 0)
            return
        taking = taking.concat(fresh)
        const unwatched = fresh.filter(id => !watched.includes(id))
        if (unwatched.length) {
            watched = watched.concat(unwatched)
            liveCapture.watch(unwatched, Tokens.switcherLiveFps)
        }
        overdue.restart()
        takeFramed()
    }

    function takeNext(): void {
        const room = Tokens.switcherStillsAtOnce - taking.length
        if (room <= 0 || waiting.length === 0)
            return
        const next = waiting.slice(0, room)
        waiting = waiting.slice(room)
        take(next)
    }

    function takeFramed(): void {
        for (const id of watched) {
            const still = stillNamed(id)
            if (still && liveCapture.framed.includes(id) && (taking.includes(id) || !still.taken))
                still.take()
        }
    }

    function passLate(): void {
        taking = []
        takeNext()
    }

    function letGo(ids: var): void {
        taking = taking.filter(id => !ids.includes(id))
        const done = ids.filter(id => id !== live)
        if (done.length) {
            watched = watched.filter(id => !done.includes(id))
            liveCapture.unwatch(done)
        }
        takeNext()
    }

    LiveCapture {
        id: liveCapture
        tickRate: Tokens.switcherLiveFps
        onFramedChanged: stills.takeFramed()
    }

    Timer {
        id: rest
        interval: Tokens.switcherRestMs
        onTriggered: stills.showLive()
    }
    Timer {
        id: overdue
        interval: Tokens.switcherStillWaitMs
        onTriggered: stills.passLate()
    }

    Repeater {
        id: each
        model: stills.windows

        WindowStill {
            required property var model
            width: stills.width
            height: stills.height
            capture: liveCapture
            window: model
            onTook: stills.letGo([window.stable_id])
        }
    }

    FramePulse {
        visible: stills.watched.length > 0
        beat: liveCapture.beat
    }
}
