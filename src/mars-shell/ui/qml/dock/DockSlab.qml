pragma ComponentBehavior: Bound
import QtQuick

Glass {
    id: slab

    required property var apps
    required property string pointedApp
    required property DockDrag drag
    required property var flashedFor
    required property bool inView
    property int pointedAt: -1
    property var droppedOrder: null
    readonly property var byId: apps.reduce((found, app) => {
        found[app.id] = app
        return found
    }, ({}))
    readonly property real side: Tokens.dockPad - Tokens.gap / 2
    signal activated(var app)
    signal asked(var app, Item icon)
    signal pointed(string id, bool on)
    signal laidOut()
    signal hushAsked()
    signal keepAsked(string app, int index)
    signal openAsked(string id, point at)

    width: row.implicitWidth + 2 * side
    height: Tokens.dockSlab

    function slotCentre(slot: DockSlot): real {
        return hairline + row.x + slot.x + slot.width / 2
    }

    function restingPlace(slot: DockSlot): point {
        return Qt.point(x + slotCentre(slot) - Tokens.dockIcon / 2, y + hairline + row.y)
    }

    function appOf(id: string): var {
        return apps.find(app => app.id === id) ?? null
    }

    function slotFor(id: string): DockSlot {
        for (let i = 0; i < shownSlots.count; ++i) {
            const slot = shownSlots.itemAt(i) as DockSlot
            if (slot && slot.appId === id && !slot.leaving)
                return slot
        }
        return null
    }

    function centreOf(id: string): real {
        const slot = slotFor(id)
        return slot ? slotCentre(slot) : width / 2
    }

    function iconsAtRest(): var {
        if (drag.active)
            return null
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

    function wantedIds(): var {
        const listed = apps.map(app => app.id)
        if (!droppedOrder)
            return listed
        const ordered = droppedOrder.filter(id => listed.includes(id))
        return ordered.concat(listed.filter(id => !ordered.includes(id)))
    }

    function drawnPlaces(): var {
        row.forceLayout()
        const places = {}
        for (let i = 0; i < shownSlots.count; ++i) {
            const slot = shownSlots.itemAt(i) as DockSlot
            if (slot)
                places[slot.appId] = slot.drawnX
        }
        return places
    }

    function keepPlaces(places: var): void {
        row.forceLayout()
        for (let i = 0; i < shownSlots.count; ++i) {
            const slot = shownSlots.itemAt(i) as DockSlot
            if (slot && !slot.carried && places[slot.appId] !== undefined)
                slot.keepAt(places[slot.appId])
        }
    }

    function sync(animate: bool): void {
        const wanted = wantedIds()
        let places = null
        for (let i = 0; i < slots.count; ++i)
            if (!slots.get(i).leaving && wanted.indexOf(slots.get(i).appId) < 0)
                slots.setProperty(i, "leaving", true)
        let at = 0
        for (const id of wanted) {
            const found = liveIndex(id)
            if (found < 0) {
                slots.insert(at, { appId: id, leaving: false, arriving: animate })
            } else if (found !== at) {
                places = places ?? drawnPlaces()
                slots.move(found, found < at ? at - 1 : at, 1)
            }
            at = liveIndex(id) + 1
        }
        if (places)
            keepPlaces(places)
        findPointed()
    }

    function flashWaiting(): void {
        if (!inView)
            return
        for (const app of apps) {
            for (const window of app.windows) {
                if (!window.waiting) {
                    flashedFor.delete(window.stable_id)
                } else if (!flashedFor.has(window.stable_id)) {
                    flashedFor.add(window.stable_id)
                    slotFor(app.id)?.icon.flash(window.address)
                }
            }
        }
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

    function measureAround(id: string): void {
        let before = 0
        let kept = 0
        let seen = false
        for (let i = 0; i < slots.count; ++i) {
            const entry = slots.get(i)
            if (entry.leaving)
                continue
            if (entry.appId === id) {
                seen = true
                continue
            }
            if (!seen)
                ++before
            if (appOf(entry.appId)?.pinned)
                ++kept
        }
        drag.home = seen ? before : -1
        drag.keptOthers = kept
    }

    function rawGapAt(x: real): int {
        let before = 0
        for (let i = 0; i < shownSlots.count; ++i) {
            const slot = shownSlots.itemAt(i) as DockSlot
            if (slot && !slot.leaving && !slot.carried && slotCentre(slot) < x)
                ++before
        }
        return before
    }

    function makeRoom(): void {
        let rank = 0
        let passedCarried = false
        for (let i = 0; i < shownSlots.count; ++i) {
            const slot = shownSlots.itemAt(i) as DockSlot
            if (!slot)
                continue
            if (slot.carried) {
                passedCarried = true
                slot.shift = 0
                continue
            }
            const opens = drag.gap >= 0 && rank >= drag.gap ? drag.room : 0
            const closes = drag.held && passedCarried ? drag.room : 0
            slot.shift = opens - closes
            if (!slot.leaving)
                ++rank
        }
    }

    function orderWith(id: string, at: int): var {
        const order = []
        for (let i = 0; i < slots.count; ++i) {
            const entry = slots.get(i)
            if (!entry.leaving && entry.appId !== id)
                order.push(entry.appId)
        }
        order.splice(at, 0, id)
        return order
    }

    function liftBegan(slot: DockSlot): void {
        const app = appOf(slot.appId)
        if (drag.active || !app)
            return
        const drawnAt = mapFromItem(slot.icon, 0, 0)
        drag.begin(app, slot.width, Qt.point(x + drawnAt.x, y + drawnAt.y))
        measureAround(slot.appId)
        drag.rawGap = drag.home
        drag.held = true
        hushAsked()
    }

    function outOfDock(): bool {
        const centre = Qt.point(drag.origin.x + drag.travel.x + Tokens.dockIcon / 2, drag.origin.y + drag.travel.y + Tokens.dockIcon / 2)
        const away = Math.max(y - centre.y, centre.y - (y + height), x - centre.x, centre.x - (x + width))
        return away > (drag.placing ? Tokens.dockPullBack : Tokens.dockPullOut)
    }

    function liftMoved(dx: real, dy: real): void {
        if (!drag.held)
            return
        drag.travel = Qt.point(dx, dy)
        drag.placing = outOfDock()
        followRow()
    }

    function liftOver(dropped: bool): void {
        if (!drag.held)
            return
        const id = drag.appId
        const opens = dropped && drag.placing
        const keepAt = dropped && drag.gap !== drag.home ? drag.gap : -1
        drag.held = false
        if (opens) {
            openAsked(id, Qt.point(drag.origin.x + drag.travel.x, drag.origin.y + drag.travel.y))
            return
        }
        if (dropped)
            drag.leftDock = false
        if (keepAt >= 0) {
            droppedOrder = orderWith(id, keepAt)
            sync(false)
            keepAsked(id, keepAt)
        }
        flyHome()
    }

    function flyHome(): void {
        row.forceLayout()
        const placed = slotFor(drag.appId)
        drag.land(placed ? restingPlace(placed) : drag.origin)
    }

    function letGoAnswered(opened: bool): void {
        if (!drag.active || drag.held || drag.landing)
            return
        if (opened)
            drag.vanish()
        else
            flyHome()
    }

    function callOff(): void {
        if (drag.placing)
            liftOver(false)
    }

    function orderAnswered(): void {
        droppedOrder = null
        sync(true)
    }

    function followList(): void {
        if (!drag.active)
            return
        const app = appOf(drag.appId)
        if (app) {
            drag.app = app
            measureAround(drag.appId)
            followRow()
            makeRoom()
        } else if (!drag.landing) {
            drag.end()
        }
    }

    function followRow(): void {
        if (drag.held) {
            drag.rawGap = rawGapAt(drag.origin.x + drag.travel.x + Tokens.dockIcon / 2 - x)
        } else if (drag.landing && !drag.vanishing) {
            const slot = slotFor(drag.appId)
            if (slot)
                drag.landingAt = restingPlace(slot)
        }
    }

    onPointedAppChanged: findPointed()
    onAppsChanged: {
        sync(true)
        flashWaiting()
        followList()
        laidOut()
    }
    onXChanged: followRow()
    onInViewChanged: flashWaiting()
    Component.onCompleted: sync(false)

    backdrop: DockEdgeLight {
        anchors.fill: parent
        radius: slab.radius
        lit: slab.pointedAt >= 0
        centre: slab.pointedAt >= 0 ? slab.centreOf(slab.pointedApp) : 0
    }

    ListModel { id: slots }

    Connections {
        target: slab.drag

        function onGapChanged(): void {
            slab.makeRoom()
        }

        function onActiveChanged(): void {
            if (!slab.drag.active)
                slab.laidOut()
        }
    }

    Row {
        id: row
        x: slab.side - slab.hairline
        y: Tokens.dockPad - slab.hairline
        onPositioningComplete: slab.followRow()

        Repeater {
            id: shownSlots
            model: slots

            DockSlot {
                id: slot
                app: slab.byId[slot.appId] ?? null
                pointedAt: slab.pointedAt
                drag: slab.drag
                onActivated: slab.activated(slot.drawnApp)
                onAsked: icon => slab.asked(slot.drawnApp, icon)
                onPointed: on => slab.pointed(slot.appId, on)
                onRested: slab.laidOut()
                onLiftStarted: slab.liftBegan(slot)
                onLiftMoved: (dx, dy) => slab.liftMoved(dx, dy)
                onLiftOver: dropped => slab.liftOver(dropped)
                onGone: {
                    const id = slot.appId
                    Qt.callLater(() => slab.drop(id))
                }
            }
        }
    }
}
