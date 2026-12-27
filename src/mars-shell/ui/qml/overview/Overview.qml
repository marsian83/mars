pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: panel

    property bool isOpen: false
    property var model: null
    property bool tracking: false
    property bool closing: false
    property bool composed: false
    property int zoomWs: 0
    property int hover: -1
    property string hoverWindow: ""
    property int hoverBadge: 0
    property bool stripMoving: false
    property int stripOwed: 0
    property var chosenAfterStrip: null
    property int session: 0
    property int selected: -1
    property var pointerRest: null
    property bool pointed: false
    property string swipe: ""
    property string arrival: ""
    property string asked: ""
    property bool pinching: false
    readonly property bool interactive: shown && !closing && !pinching && camera.value >= 0.999 && !camera.moving && !hold.running
    readonly property real progress: camera.value
    signal gone()

    name: "overview"
    layer: LayerSurface.Overlay
    anchors: LayerSurface.AnchorTop | LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    exclusiveZone: -1
    keyboard: LayerSurface.KeyboardExclusive
    output: Shell.pinnedOutput !== "" ? Shell.pinnedOutput : (model ? model.monitor : "")

    function toggle(a: var): void { isOpen ? cancel(false) : open(a) }
    function open(a: var): void { begin(false, "") }
    function close(): void { cancel(false) }

    function begin(followFingers: bool, monitor: string): void {
        if (isOpen)
            return
        isOpen = true
        asked = Shell.pinnedOutput !== "" ? Shell.pinnedOutput : monitor
        tracking = followFingers
        hold.jump(followFingers ? 1 : 0)
        closing = false
        composed = false
        hover = -1
        hoverWindow = ""
        hoverBadge = 0
        stripMoving = false
        stripOwed = 0
        chosenAfterStrip = null
        session += 1
        selected = -1
        pointerRest = null
        pointed = false
        arrival = ""
        camera.jump(0)
        Core.call("hypr.overview", { monitor: asked }, (ok, model) => {
            if (!panel.isOpen)
                return
            if (!ok) {
                panel.finish()
                return
            }
            panel.watch(model)
        })
    }

    function watch(read: var): void {
        model = read
        zoomWs = read.active
        const mine = []
        const others = []
        for (const space of read.workspaces)
            for (const w of space.windows)
                if (w.stable_id !== "")
                    (space.num === read.active ? mine : others).push(w.stable_id)
        panel.capture.tickRate = mine.length ? Tokens.overviewLiveFps : Tokens.overviewOthersFps
        panel.capture.start(read.monitor)
        panel.capture.watch(mine, Tokens.overviewLiveFps)
        panel.capture.watch(others, Tokens.overviewOthersFps)
        panel.shotWait.restart()
    }

    function reveal(): void {
        panel.shotWait.stop()
        if (!isOpen || shown || !model)
            return
        if (pinching)
            pinch.follow()
        if (!isOpen)
            return
        shown = true
        Shell.setShown(name, true)
        keyCatcher.forceActiveFocus()
    }

    function finish(): void {
        panel.shotWait.stop()
        panel.capture.stop()
        if (shown)
            DepthHandoff.handedOver(output, stage.handedBack)
        shown = false
        Shell.setShown(name, false)
        isOpen = false
        pinching = false
        model = null
        gone()
    }

    function settle(): void {
        tracking = false
        if (!shown)
            return
        arrival = ""
        camera.ease(1, PinchMath.openMs(progress), Zoom.EaseOut)
    }

    function closeTo(num: int, ms: int, curve: int): void {
        if (closing)
            return
        closing = true
        tracking = false
        pinching = false
        stage.forget()
        zoomWs = num
        arrival = "closed"
        camera.ease(0, ms, curve)
    }

    function cancel(released: bool): void {
        if (!shown) {
            if (isOpen)
                finish()
            return
        }
        if (released)
            closeTo(model.active, PinchMath.closeMs(progress), Zoom.EaseOut)
        else
            closeTo(model.active, PinchMath.fullCloseMs, Zoom.EaseInOut)
    }

    function choose(num: int, address: string): void {
        if (closing)
            return
        if (stripMoving) {
            stripOwed = 0
            chosenAfterStrip = { num: num, address: address }
            return
        }
        if (address !== "")
            Core.call("hypr.focus_window", { address: address }, Core.logged("overview: focus window"))
        else if (num !== model.active)
            Core.call("hypr.focus_workspace", { num: num }, Core.logged("overview: focus workspace"))
        closeTo(num, PinchMath.fullCloseMs, Zoom.EaseInOut)
    }

    function pinchAt(zoom: real): void {
        camera.jump(zoom)
    }

    function enterPinched(num: int): void {
        if (num !== model.active)
            Core.call("hypr.focus_workspace", { num: num }, Core.logged("overview: focus workspace"))
        closing = true
        stage.forget()
        zoomWs = num
    }

    function leavePinch(grip: real): void {
        hold.jump(grip)
        pinching = false
        tracking = false
        arrival = ""
        camera.jump(1)
    }

    function moveWindow(win: var, from: int, to: int): void {
        const read = JSON.parse(JSON.stringify(model))
        const source = read.workspaces.find(s => s.num === from)
        const moving = source.windows.find(w => w.address === win.address)
        source.windows = source.windows.filter(w => w !== moving)
        read.workspaces.find(s => s.num === to).windows.push(moving)
        model = read
        Core.call("hypr.move_window", { address: win.address, num: to }, Core.logged("overview: move window"))
        panel.reread.restart()
    }

    function scrollStrip(num: int, side: int): void {
        if (closing || !model.focused || num !== model.active)
            return
        if (stripMoving) {
            stripOwed = Math.sign(stripOwed) === -side ? side : Math.max(-Tokens.overviewStripOwedMost, Math.min(Tokens.overviewStripOwedMost, stripOwed + side))
            return
        }
        const space = model.workspaces.find(s => s.num === num)
        if (!(side < 0 ? space.hidden.before : space.hidden.after))
            return
        stripMoving = true
        const askedIn = session
        Core.call("hypr.scroll_strip", { side: side < 0 ? "before" : "after", monitor: asked }, (ok, reply) => {
            if (askedIn !== panel.session)
                return
            panel.stripMoving = false
            const chosen = panel.chosenAfterStrip
            panel.chosenAfterStrip = null
            if (!ok || !panel.isOpen || panel.closing) {
                panel.stripOwed = 0
                if (chosen && panel.isOpen && !panel.closing)
                    panel.choose(chosen.num, chosen.address)
                return
            }
            panel.composed = true
            panel.model = reply.model
            stage.slideFrom(-reply.shift)
            if (chosen) {
                panel.choose(chosen.num, chosen.address)
                return
            }
            const owed = panel.stripOwed
            panel.stripOwed = 0
            if (owed === 0)
                return
            panel.scrollStrip(num, Math.sign(owed))
            if (panel.stripMoving)
                panel.stripOwed = owed - Math.sign(owed)
        })
    }

    function track(p: real): void {
        if (closing)
            return
        camera.follow(PinchMath.stretched(p))
    }

    onFirstFrame: {
        if (!tracking && !closing && !pinching) {
            arrival = ""
            camera.ease(1, PinchMath.fullOpenMs, Zoom.EaseOut)
        }
    }

    Item {
        id: keyCatcher
        width: panel.width
        height: panel.height
        Keys.onPressed: event => panel.keys.pressed(event)

        Zoom {
            id: camera
            followRate: Tokens.overviewFollowRate
            onArrived: {
                const meant = panel.arrival
                panel.arrival = ""
                if (meant === "closed")
                    panel.finish()
            }
        }

        Spring {
            id: hold
            feel: Feels.page
            target: panel.tracking ? 1 : 0
        }

        CoverPose {
            id: pose
            progress: camera.value
        }

        OverviewStage {
            id: stage
            anchors.fill: parent
            opacity: pose.opacity
            layer.enabled: pose.fading
            overview: panel
            capture: panel.capture
            zoom: pose.at
            grip: !pose.travels ? 0 : panel.pinching ? pinch.grip : hold.value
            offset: pose.travels && panel.pinching ? pinch.offset : Qt.point(0, 0)
            wallpaper: panel.wallpaperTopic.data
        }

        OverviewPinch {
            id: pinch
            overview: panel
            stage: stage
        }
    }

    readonly property OverviewKeys keys: OverviewKeys { overview: panel; columns: stage.columns }
    readonly property LiveCapture capture: LiveCapture { onScreenReady: panel.reveal() }
    readonly property Topic wallpaperTopic: Topic { name: "wallpaper" }
    readonly property OverviewSwipe swipes: OverviewSwipe { overview: panel }
    readonly property Timer shotWait: Timer { interval: Tokens.overviewShotWaitMs; onTriggered: panel.reveal() }
    readonly property Timer reread: Timer {
        interval: Tokens.overviewMovedReadMs
        onTriggered: Core.call("hypr.overview", { monitor: panel.asked }, (ok, model) => {
            if (!ok || !panel.isOpen || panel.closing)
                return
            panel.model = model
            panel.composed = true
            if (panel.selected !== -1 && !model.workspaces.some(s => s.num === panel.selected))
                panel.selected = model.active
        })
    }
}
