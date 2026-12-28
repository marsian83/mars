pragma ComponentBehavior: Bound
import QtQuick

AppSurface {
    id: app

    property bool cardOnly: false
    property bool _opaque: false
    property int _fullscreen: 0
    blurAreasOnly: cardOnly
    moveBand: cardOnly ? 0 : Tokens.windowMoveBand
    Concentric.radius: Tokens.window
    Concentric.defaultRadius: Tokens.defaultWindow

    function open(): void {
        if (shown)
            raise()
        shown = true
        Shell.setShown(name, true)
    }
    function close(): void {
        shown = false
        Shell.setShown(name, false)
    }
    function toggle(): void { shown ? close() : open() }
    onClosed: Shell.setShown(name, false)
    onWindowChanged: {
        _opaque = false
        _fullscreen = 0
    }
    on_FullscreenChanged: windowMenu.refresh()
    onMenuAsked: at => {
        if (Tokens.windowsFloat)
            windowMenu.openAt(at)
    }

    readonly property Topic focusedWindow: Topic {
        name: app.active && !app.cardOnly ? "hypr.active" : ""
        onChanged: {
            const focused = data
            if (ready && focused.pid === Shell.pid && focused.title === app.title) {
                app._opaque = focused.opaque
                app._fullscreen = focused.fullscreen
            }
        }
    }

    GlassFace {
        visible: !app.cardOnly
        width: app.width
        height: app.height
        radius: Shell.inBrowser ? Tokens.window : 0
        edgeAlpha: 0
        ground: app._opaque ? 1 : Tokens.windowGlassAlpha
        rim: Theme.dark ? Tokens.windowGlassRimDark : Tokens.windowGlassRimLight
    }

    Loader {
        id: windowMenu
        anchors.fill: parent
        active: false
        sourceComponent: Menu {}

        function choices(): var {
            const sizing = app._fullscreen > 1 ? [] : [[app._fullscreen === 1 ? "Restore" : "Maximize", () => app.window.showNormal()]]
            return [["Minimize", () => app.window.showMinimized()], ...sizing, null, ["Close", () => app.window.close()]]
        }
        function refresh(): void {
            const menu = item as Menu
            if (menu?.open)
                menu.choices = choices()
        }
        function openAt(at: point): void {
            active = true
            const menu = item as Menu
            menu.popup(windowMenu, at.x, at.y, choices(), "")
        }
    }

    Loader {
        z: 1000
        Component.onCompleted: {
            if (Shell.inBrowser && !app.cardOnly)
                setSource("../../browser/WebWindowFinish.qml", { app: app })
        }
    }
}
