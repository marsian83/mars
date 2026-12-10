pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: surface

    required property var apps
    required property bool wanted
    readonly property var surfaces: [surface, popup, menu]
    readonly property var monitor: monitors.list.find(row => row.id === surface.screenName) ?? null
    property string sentSlots: ""
    property bool raised: false

    name: "dock"
    layer: LayerSurface.Top
    anchors: LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    output: Shell.focusedOutput
    keyboard: LayerSurface.KeyboardNone
    exclusiveZone: wanted ? Tokens.dockSlab + Tokens.dockEdge : 0
    shown: wanted || drop.value < implicitHeight - 0.5
    implicitHeight: Tokens.shadowRoom[1] + Tokens.dockSlab + Tokens.dockEdge

    function act(verb: string, args: var): void {
        Core.call(`dock.${verb}`, args, Core.logged(`dock: ${verb}`))
    }

    function appOf(id: string): var {
        return apps.find(app => app.id === id) ?? null
    }

    function rectOnOutput(item: Item): rect {
        const inWindow = item.mapToItem(null, 0, 0, item.width, item.height)
        return Qt.rect(inWindow.x, screenSize.height - height + inWindow.y, inWindow.width, inWindow.height)
    }

    function reportSlots(): void {
        const icons = wanted && monitor && !drop.running ? slab.iconsAtRest() : null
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
            pointer.hush()
            act("slots", { rects: {} })
        }
    }
    onSizeChanged: Qt.callLater(reportSlots)
    onMonitorChanged: Qt.callLater(reportSlots)

    Topic { id: monitors; name: surface.wanted ? "hypr.monitors" : "" }

    Spring {
        id: drop
        feel: surface.raised ? Feels.enter : Feels.leave
        target: surface.raised ? 0 : surface.implicitHeight
        onRunningChanged: if (!running) Qt.callLater(surface.reportSlots)
    }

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

    DockPopup {
        id: popup
        output: surface.output
        app: pointer.shownApp !== "" ? surface.appOf(pointer.shownApp) : null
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
        x: Math.round((surface.width - width) / 2)
        y: surface.height - Tokens.dockEdge - height
        transform: Translate { y: drop.value }
        apps: surface.apps
        pointedApp: surface.raised ? pointer.pointedApp : ""
        onActivated: app => surface.activate(app)
        onAsked: (app, icon) => {
            pointer.hush()
            menu.over(surface.rectOnOutput(icon), surface.menuFor(app), app.name)
        }
        onPointed: (id, on) => pointer.entered(id, on)
        onLaidOut: Qt.callLater(surface.reportSlots)
    }
}
