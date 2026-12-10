pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: surface

    required property var apps

    name: "dock"
    layer: LayerSurface.Top
    anchors: LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    output: Shell.focusedOutput
    keyboard: LayerSurface.KeyboardNone
    exclusiveZone: Tokens.dockSlab + Tokens.dockEdge
    implicitHeight: Tokens.dockRoomAbove + Tokens.dockSlab + Tokens.dockEdge
    shown: true

    function act(verb: string, args: var): void {
        Core.call(`dock.${verb}`, args, Core.logged(`dock: ${verb}`))
    }

    function appOf(id: string): var {
        return apps.find(app => app.id === id) ?? null
    }

    function activate(app: var, icon: DockIcon): void {
        pointer.hush()
        if (app.windows.length === 0)
            icon.launched()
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

    function region(): void {
        setInputItems(menu.open ? [] : [slab, popup.body])
    }

    Component.onCompleted: region()

    DockPointer {
        id: pointer
        apps: surface.apps
    }

    DockPopup {
        id: popup
        y: slab.y - Tokens.gap - height
        app: pointer.shownApp !== "" ? surface.appOf(pointer.shownApp) : null
        centre: slab.x + slab.centreOf(popup.drawnId)
        roomWidth: surface.width
        onPicked: address => {
            pointer.hush()
            surface.act("focus", { address: address })
        }
        onClosing: address => surface.act("close", { address: address })
        onHovered: on => pointer.overPopup = on
    }

    DockSlab {
        id: slab
        objectName: "dock.slab"
        x: Math.round((surface.width - width) / 2)
        y: surface.height - Tokens.dockEdge - height
        apps: surface.apps
        onActivated: (app, icon) => surface.activate(app, icon)
        onAsked: (app, icon) => {
            pointer.hush()
            menu.over(icon, surface.menuFor(app), app.name)
        }
        onPointed: (id, on) => pointer.entered(id, on)
    }

    Menu {
        id: menu
        onOpenChanged: surface.region()
    }
}
