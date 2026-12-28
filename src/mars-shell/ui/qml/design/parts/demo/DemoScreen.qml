pragma ComponentBehavior: Bound
import QtQuick
import "ShortcutScripts.js" as Scripts

Item {
    id: screen

    required property var scene

    readonly property real barHeight: Tokens.demoBarHeight
    readonly property real gapsOut: scene.gaps ? Tokens.demoGapsOut : 0
    readonly property real gapsIn: scene.gaps ? 4 : 0
    readonly property real workspaceGap: 18
    readonly property real pitch: width + workspaceGap
    readonly property real overviewScale: 0.3
    readonly property real overviewDim: 0.35
    readonly property real cardCorner: 14
    readonly property real hang: 4
    readonly property real noteGap: 4
    readonly property real ringSize: 46
    readonly property real dimAlpha: 0.4
    readonly property real nightAlpha: 0.22
    readonly property real flashAlpha: 0.7
    readonly property int maxToasts: 3
    readonly property rect usable: Qt.rect(gapsOut, (scene.bar ? barHeight : 0) + gapsOut,
        width - 2 * gapsOut, height - (scene.bar ? barHeight : 0) - 2 * gapsOut)
    readonly property var tileTable: Scripts.tiles(split.value, splitY.value)
    readonly property var occupied: scene.windows.filter(window => window.shown).map(window => window.ws)
    readonly property point dockCentre: Qt.point(dockItem.x + dockItem.width / 2, dockItem.y + dockItem.height / 2)
    readonly property point zoomOrigin: spot(scene.pointer ?? [0.5, 0.5])

    function spot(fraction: var): point {
        return Qt.point(usable.x + fraction[0] * usable.width, usable.y + fraction[1] * usable.height)
    }
    function placed(tile: string): rect {
        if (tile === "fullscreen")
            return Qt.rect(0, 0, width, height)
        const f = tileTable[tile] ?? tileTable.full
        const x0 = usable.x + f[0] * usable.width + (f[0] > 0 ? gapsIn / 2 : 0)
        const y0 = usable.y + f[1] * usable.height + (f[1] > 0 ? gapsIn / 2 : 0)
        const x1 = usable.x + (f[0] + f[2]) * usable.width - (f[0] + f[2] < 1 ? gapsIn / 2 : 0)
        const y1 = usable.y + (f[1] + f[3]) * usable.height - (f[1] + f[3] < 1 ? gapsIn / 2 : 0)
        return Qt.rect(x0, y0, x1 - x0, y1 - y0)
    }
    function member(index: int): bool {
        return scene.group !== null && scene.group.members.indexOf(index) >= 0
    }

    Spring { id: split; feel: Feels.glide; target: screen.scene.split }
    Spring { id: splitY; feel: Feels.glide; target: screen.scene.splitY }
    Spring { id: strip; feel: Feels.page; target: screen.scene.ws }
    Spring { id: overview; feel: Feels.glide; target: screen.scene.overview ? 1 : 0 }
    Spring { id: barShown; feel: Feels.glide; target: screen.scene.bar && !screen.scene.cover ? 1 : 0 }

    Rectangle {
        anchors.fill: parent
        color: Theme.bg
        opacity: overview.value * screen.overviewDim
    }

    Item {
        id: world
        width: screen.width
        height: screen.height
        transform: [
            Translate { x: -strip.value * screen.pitch },
            Scale {
                origin.x: screen.width / 2
                origin.y: screen.height / 2
                xScale: 1 - overview.value * (1 - screen.overviewScale)
                yScale: xScale
            }
        ]

        Repeater {
            model: screen.occupied.length > 0 ? Math.max(...screen.occupied) + 1 : 1
            RoundedBox {
                required property int index
                x: index * screen.pitch
                width: screen.width
                height: screen.height
                radius: screen.cardCorner
                color: "transparent"
                border.width: 2
                border.color: index === screen.scene.ws ? Theme.accent : Theme.alpha(Theme.fg, Tokens.divider * 2)
                opacity: overview.value
            }
        }
        Repeater {
            model: screen.scene.windows.length
            DemoWindow {
                required property int index
                readonly property var windowState: screen.scene.windows[index]
                readonly property bool grouped: screen.member(index)
                readonly property rect tile: screen.placed(grouped ? screen.scene.group.tile : windowState.tile)
                place: Qt.rect(tile.x + windowState.ws * screen.pitch, tile.y, tile.width, tile.height)
                app: windowState.app
                shown: windowState.shown && (!grouped || screen.scene.group.members[screen.scene.group.active] === index)
                focused: screen.scene.focus === index && !screen.scene.overview
                lifted: windowState.lifted
                solid: windowState.solid
                flash: focused && screen.scene.flashWindow
                tabs: grouped ? screen.scene.group.members.length : 0
                tab: grouped ? screen.scene.group.active : 0
                typed: screen.scene.focus === index ? screen.scene.typed : 0
                marked: screen.scene.marked
                dented: windowState.dented
                sunk: windowState.sunk
                buttons: windowState.buttons
                sinkBy: Qt.point(screen.dockCentre.x + windowState.ws * screen.pitch - (place.x + place.width / 2), screen.dockCentre.y - (place.y + place.height / 2))
                onDentedChanged: if (dented) dentAt = mapFromItem(pointer, 0, 0)
                z: (windowState.tile === "fullscreen" ? 4 : 0) + (windowState.lifted ? 2 : 0) + (focused ? 1 : 0)
            }
        }
    }

    DemoBar {
        width: screen.width
        height: screen.barHeight
        y: -screen.barHeight * (1 - barShown.value)
        opacity: barShown.value
        workspace: screen.scene.ws
        occupied: screen.occupied
        recording: screen.scene.recording
        pulse: screen.scene.pulse
    }

    DemoSelection {
        anchors.fill: parent
        shown: screen.scene.shoot
        anchor: screen.scene.anchor ? screen.spot(screen.scene.anchor) : Qt.point(-1, -1)
        reach: Qt.point(pointer.tipX, pointer.tipY)
        dimAlpha: screen.dimAlpha
    }

    Rectangle {
        id: lensDim
        anchors.fill: parent
        color: Theme.bg
        opacity: lensOn.value * screen.dimAlpha
        Spring { id: lensOn; feel: Feels.fade; target: screen.scene.lens ? 1 : 0 }
    }
    RoundedBox {
        readonly property point centre: screen.spot(screen.scene.pointer ?? [0.5, 0.5])
        x: centre.x - width / 2
        y: centre.y - height / 2
        width: screen.ringSize
        height: screen.ringSize
        radius: width / 2
        color: Theme.alpha(Theme.accent, Tokens.hover * 2)
        border.width: 2
        border.color: Theme.accent
        scale: Math.max(0, ringOn.value)
        opacity: Tokens.unit(ringOn.value)
        Spring { id: ringOn; feel: Feels.pop; target: screen.scene.ring ? 1 : 0 }
    }

    DemoCard {
        kind: screen.scene.panel
        query: screen.scene.query
        x: kind === "notifications" ? screen.width - width - screen.hang * 2 : (screen.width - width) / 2
        y: kind === "lens" ? screen.height - height - screen.hang * 3 : kind === "power" ? (screen.height - height) / 2 : screen.barHeight + screen.hang * 3
        origin: kind === "notifications" ? Qt.point(1, 0) : kind === "lens" ? Qt.point(0.5, 1) : Qt.point(0.5, 0.3)
    }

    Repeater {
        model: screen.maxToasts
        DemoNote {
            id: toast
            required property int index
            readonly property int fromTop: screen.scene.toasts - 1 - index
            kind: index === screen.scene.toasts - 1 ? screen.scene.toastKind : "message"
            active: index < screen.scene.toasts
            x: screen.hang * 2
            y: screen.barHeight + screen.hang * 2 + Math.max(0, stack.value) * (height + screen.noteGap)
            Spring { id: stack; feel: Feels.glide; target: Math.max(0, toast.fromTop) }
        }
    }
    DemoNote {
        kind: screen.scene.thumb === "" ? "" : screen.scene.thumb
        origin: Qt.point(1, 1)
        x: screen.width - width - screen.hang * 2
        y: screen.height - height - screen.hang * 2
    }
    DemoNote {
        kind: screen.scene.swatch ? "swatch" : ""
        origin: Qt.point(1, 1)
        x: screen.width - width - screen.hang * 2
        y: screen.height - height - screen.hang * 2
    }
    DemoDock {
        id: dockItem
        shown: screen.scene.dock
        x: (screen.width - width) / 2
        y: screen.height - height - screen.hang * 2
    }
    DemoNote {
        kind: screen.scene.pill ? "listening" : ""
        origin: Qt.point(0.5, 1)
        x: (screen.width - width) / 2
        y: screen.height - height - screen.hang * 3
    }
    DemoOsd {
        kind: screen.scene.osd
        level: screen.scene.level
        x: (screen.width - width) / 2
        y: screen.height - height - screen.hang * 3
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.orange
        opacity: night.value * screen.nightAlpha
        Spring { id: night; feel: Feels.glide; target: screen.scene.night ? 1 : 0 }
    }
    Rectangle {
        anchors.fill: parent
        color: Theme.fgBright
        opacity: flash.value * screen.flashAlpha
        Spring { id: flash; feel: Feels.fade; target: screen.scene.flash ? 1 : 0 }
    }
    DemoPointer {
        id: pointer
        at: screen.spot(screen.scene.pointer ?? [0.5, 0.5])
        shown: screen.scene.pointer !== null
        pressed: screen.scene.pressed
        cross: screen.scene.cross
        grow: screen.scene.grow
        brisk: screen.scene.brisk
    }
    DemoLock {
        anchors.fill: parent
        shown: screen.scene.locked
    }
    Rectangle {
        anchors.fill: parent
        color: "black"
        opacity: dark.value
        Spring { id: dark; feel: Feels.glide; target: screen.scene.dark ? 1 : 0 }
    }
}
