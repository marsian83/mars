pragma ComponentBehavior: Bound
import QtQuick

AppSurface {
    id: app

    property bool cardOnly: false
    property bool _opaque: false
    blurAreasOnly: cardOnly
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
    onWindowChanged: _opaque = false

    readonly property Topic focusedWindow: Topic {
        name: app.active && !app.cardOnly ? "hypr.active" : ""
        onChanged: {
            const focused = data
            if (ready && focused.pid === Shell.pid && focused.title === app.title)
                app._opaque = focused.opaque
        }
    }

    GlassFace {
        visible: !app.cardOnly
        width: app.width
        height: app.height
        radius: 0
        edgeAlpha: 0
        ground: app._opaque ? 1 : Tokens.windowGlassAlpha
        rim: Theme.dark ? Tokens.windowGlassRimDark : Tokens.windowGlassRimLight
    }
}
