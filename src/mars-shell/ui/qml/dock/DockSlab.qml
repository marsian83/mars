pragma ComponentBehavior: Bound
import QtQuick

Glass {
    id: slab

    required property var apps
    required property string pointedApp
    property int pointedAt: -1
    readonly property var byId: apps.reduce((found, app) => {
        found[app.id] = app
        return found
    }, ({}))
    readonly property real side: Tokens.dockPad - Tokens.gap / 2
    signal activated(var app, DockIcon icon)
    signal asked(var app, Item icon)
    signal pointed(string id, bool on)
    signal laidOut()

    width: row.implicitWidth + 2 * side
    height: Tokens.dockSlab

    function centreOf(id: string): real {
        for (let i = 0; i < shownSlots.count; ++i) {
            const slot = shownSlots.itemAt(i) as DockSlot
            if (slot && slot.appId === id && !slot.leaving)
                return hairline + row.x + slot.x + slot.width / 2
        }
        return width / 2
    }

    function iconsAtRest(): var {
        row.forceLayout()
        const icons = {}
        for (let i = 0; i < shownSlots.count; ++i) {
            const slot = shownSlots.itemAt(i) as DockSlot
            if (!slot || !slot.resting)
                return null
            if (!slot.leaving)
                icons[slot.appId] = slot.icon
        }
        return icons
    }

    function liveIndex(id: string): int {
        for (let i = 0; i < slots.count; ++i)
            if (!slots.get(i).leaving && slots.get(i).appId === id)
                return i
        return -1
    }

    function findPointed(): void {
        pointedAt = pointedApp === "" ? -1 : liveIndex(pointedApp)
    }

    function sync(animate: bool): void {
        const wanted = apps.map(app => app.id)
        for (let i = 0; i < slots.count; ++i)
            if (!slots.get(i).leaving && wanted.indexOf(slots.get(i).appId) < 0)
                slots.setProperty(i, "leaving", true)
        let at = 0
        for (const id of wanted) {
            const found = liveIndex(id)
            if (found < 0)
                slots.insert(at, { appId: id, leaving: false, arriving: animate })
            else if (found !== at)
                slots.move(found, found < at ? at - 1 : at, 1)
            at = liveIndex(id) + 1
        }
        findPointed()
    }

    function drop(id: string): void {
        for (let i = 0; i < slots.count; ++i) {
            if (slots.get(i).leaving && slots.get(i).appId === id) {
                slots.remove(i)
                findPointed()
                return
            }
        }
    }

    onPointedAppChanged: findPointed()
    onAppsChanged: {
        sync(true)
        laidOut()
    }
    Component.onCompleted: sync(false)

    backdrop: DockEdgeLight {
        anchors.fill: parent
        radius: slab.radius
        lit: slab.pointedAt >= 0
        centre: slab.pointedAt >= 0 ? slab.centreOf(slab.pointedApp) : 0
    }

    ListModel { id: slots }

    Row {
        id: row
        x: slab.side - slab.hairline
        y: Tokens.dockPad - slab.hairline

        Repeater {
            id: shownSlots
            model: slots

            DockSlot {
                id: slot
                app: slab.byId[slot.appId] ?? null
                pointedAt: slab.pointedAt
                onActivated: icon => slab.activated(slot.drawnApp, icon)
                onAsked: icon => slab.asked(slot.drawnApp, icon)
                onPointed: on => slab.pointed(slot.appId, on)
                onRested: slab.laidOut()
                onGone: {
                    const id = slot.appId
                    Qt.callLater(() => slab.drop(id))
                }
            }
        }
    }
}
