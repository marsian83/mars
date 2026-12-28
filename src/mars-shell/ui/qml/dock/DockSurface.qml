pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: surface

    required property var apps
    required property bool wanted
    required property var flashedFor
    property bool covered: false
    readonly property real slabWidth: slab.width
    readonly property var surfaces: [surface, popup, menu, lift]
    readonly property var monitor: monitors.list.find(row => row.id === surface.screenName) ?? null
    property string sentSlots: ""
    property bool raised: false
    property int pinsAsked: 0

    name: "dock"
    layer: LayerSurface.Top
    anchors: LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    output: Shell.focusedOutput
    keyboard: LayerSurface.KeyboardNone
    exclusiveZone: wanted ? Tokens.dockSlab + Tokens.dockEdge : 0
    shown: wanted || edge.shown
    implicitHeight: Tokens.shadowRoom[1] + Tokens.dockSlab + Tokens.dockEdge

    function act(verb: string, args: var): void {
        Core.call(`dock.${verb}`, args, Core.logged(`dock: ${verb}`))
    }

    function appOf(id: string): var {
        return apps.find(app => app.id === id) ?? null
    }

    function iconCentres(): var {
        const centres = {}
        for (const app of apps)
            centres[app.id] = slab.x + slab.centreOf(app.id)
        return centres
    }

    function rectOnOutput(item: Item): rect {
        const inWindow = item.mapToItem(null, 0, 0, item.width, item.height)
        return Qt.rect(inWindow.x, screenSize.height - height + inWindow.y, inWindow.width, inWindow.height)
    }

    function reportSlots(): void {
        const icons = wanted && monitor && !edge.moving ? slab.iconsAtRest() : null
        if (!icons)
            return
        const rects = {}
        for (const id in icons) {
            const at = rectOnOutput(icons[id])
            if (at.width > 0 && at.height > 0)
                rects[id] = [Math.round(monitor.x + at.x), Math.round(monitor.y + at.y), Math.round(at.width), Math.round(at.height)]
        }
        const text = JSON.stringify(rects)
        if (text === sentSlots)
            return
        sentSlots = text
        act("slots", { rects: rects })
    }

    function keep(app: string, index: int): void {
        const logged = Core.logged("dock: pin")
        const asked = ++pinsAsked
        Core.call("dock.pin", { app: app, index: index }, (ok, error) => {
            logged(ok, error)
            if (asked === pinsAsked)
                slab.orderAnswered()
        })
    }

    function remove(app: string): void {
        const logged = Core.logged("dock: unpin")
        Core.call("dock.unpin", { app: app }, (ok, error) => {
            logged(ok, error)
            if (!ok)
                slab.removalRefused(app)
        })
    }

    function activate(app: var): void {
        pointer.hush()
        act("activate", { app: app.id })
    }

    function windowChoice(window: var): var {
        const focus = () => surface.act("focus", { address: window.address })
        const label = [["", window.title, window.minimized ? "Minimized" : ""], focus]
        return window.focused ? label.concat(["current"]) : label
    }

    function menuFor(app: var): var {
        const running = app.windows.length > 0
        const keep = app.pinned ? ["Remove from dock", () => surface.act("unpin", { app: app.id })]
                                : ["Keep in dock", () => surface.act("pin", { app: app.id })]
        const opening = [["New window", () => surface.act("new_window", { app: app.id })], keep]
        if (!running)
            return opening
        const quit = ["Quit", () => surface.act("quit", { app: app.id })]
        return app.windows.map(window => surface.windowChoice(window)).concat([null], opening, [null, quit])
    }

    function rise(): void {
        raised = wanted
    }

    Component.onCompleted: {
        setInputItems([slab])
        Qt.callLater(rise)
    }
    onWantedChanged: {
        sentSlots = ""
        if (wanted) {
            Qt.callLater(rise)
            Qt.callLater(reportSlots)
        } else {
            raised = false
            dockDrag.end()
            pointer.hush()
            act("slots", { rects: {} })
        }
    }
    onSizeChanged: Qt.callLater(reportSlots)
    onOutputChanged: dockDrag.end()
    onWindowChanged: dockDrag.end()
    onMonitorChanged: Qt.callLater(reportSlots)

    Topic { id: monitors; name: surface.wanted ? "hypr.monitors" : "" }

    Connections {
        target: Core

        function onConnectedChanged(): void {
            if (!Core.connected)
                return
            surface.sentSlots = ""
            Qt.callLater(surface.reportSlots)
        }
    }

    DockPointer {
        id: pointer
        apps: surface.apps
    }

    DockDrag { id: dockDrag }

    DockLift {
        id: lift
        output: surface.output
        drag: dockDrag
        dockTop: lift.height - surface.height
    }

    DockPopup {
        id: popup
        output: surface.output
        app: pointer.shownApp !== "" && !dockDrag.active ? surface.appOf(pointer.shownApp) : null
        centre: slab.x + slab.centreOf(popup.drawnId)
        onPicked: address => {
            pointer.hush()
            surface.act("focus", { address: address })
        }
        onCloseAsked: address => surface.act("close", { address: address })
        onMinimizeAsked: address => surface.act("minimize", { address: address })
        onHovered: on => pointer.overPopup = on
    }

    MenuLayer {
        id: menu
        name: "dock-menu"
        output: surface.output
    }

    DockSlab {
        id: slab
        objectName: "dock.slab"
        visible: !surface.covered
        x: Math.round((surface.width - width) / 2)
        y: surface.height - Tokens.dockEdge - height
        transform: EdgeRise {
            id: edge
            raised: surface.raised
            depth: surface.implicitHeight
            onMovingChanged: if (!moving) Qt.callLater(surface.reportSlots)
        }
        opacity: edge.opacity
        apps: surface.apps
        drag: dockDrag
        flashedFor: surface.flashedFor
        inView: edge.up && !surface.covered && !dockDrag.active
        pointedApp: surface.raised && !dockDrag.active ? pointer.pointedApp : ""
        onHushAsked: pointer.hush()
        onKeepAsked: (app, index) => surface.keep(app, index)
        onRemoveAsked: app => surface.remove(app)
        onActivated: app => surface.activate(app)
        onAsked: (app, icon) => {
            pointer.hush()
            menu.over(surface.rectOnOutput(icon), surface.menuFor(app), app.name)
        }
        onPointed: (id, on) => pointer.entered(id, on)
        onLaidOut: Qt.callLater(surface.reportSlots)
    }
}
