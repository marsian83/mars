pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: surface

    property int shownWorkspace: 0
    readonly property bool locked: SessionLock.stage === SessionLock.Locked
    readonly property bool launcherShown: Shell.shown.includes("launcher")
    readonly property bool overviewShown: Shell.shown.includes("overview")

    name: "wallpaper"
    layer: LayerSurface.Background
    anchors: LayerSurface.AnchorTop | LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    exclusiveZone: -1
    keyboard: LayerSurface.KeyboardNone
    inputTransparent: true
    shown: picture.ready

    function covered(): bool {
        return overviewShown || SessionLock.held
    }

    function swiped(shift: real): void {
        if (!covered())
            depthMotion.follow(shift)
    }

    function workspaceMoved(): void {
        const row = monitors.list.find(monitor => monitor.id === surface.output)
        const was = shownWorkspace
        shownWorkspace = row ? row.active_ws : 0
        if (covered() || was === 0 || shownWorkspace === 0 || shownWorkspace === was)
            return
        depthMotion.travelled(Math.sign(shownWorkspace - was))
    }

    onLockedChanged: {
        if (locked)
            depthMotion.stepBack(1)
        else if (overviewShown)
            depthMotion.rest()
        else
            depthMotion.settle()
    }
    onOverviewShownChanged: {
        if (overviewShown)
            depthMotion.rest()
        else if (!SessionLock.held)
            depthMotion.settle()
    }

    Connections {
        target: DepthHandoff
        function onHandedOver(output: string, back: real): void {
            if (output === surface.output && !SessionLock.held)
                depthMotion.stepBack(back)
        }
    }

    Topic { id: wallpaperTopic; name: "wallpaper" }
    Topic {
        id: monitors
        name: depthMotion.moves ? "hypr.monitors" : ""
        onListChanged: surface.workspaceMoved()
    }

    WorkspaceSwipe {
        output: surface.output
        listening: depthMotion.moves
        onFollowed: (to, shift) => surface.swiped(shift)
        onReleased: depthMotion.letGo()
    }

    Parallax {
        id: depthMotion
        width: surface.screenSize.width
        restDepth: surface.launcherShown && !surface.covered() ? -0.5 : 0
        hasDepthMap: picture.depthMapSource.toString() !== ""
    }

    WallpaperPicture {
        id: picture
        width: surface.screenSize.width
        height: surface.screenSize.height
        wallpaper: wallpaperTopic.data
        output: surface.output
        parallax: depthMotion
    }
}
