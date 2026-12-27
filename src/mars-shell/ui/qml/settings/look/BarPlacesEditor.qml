pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: placesEditor

    required property var bar
    required property var run
    required property bool byKeys
    readonly property var places: bar.places ?? ({})
    readonly property string connector: Screen.name
    readonly property real screenAspect: Screen.width / Screen.height
    readonly property BarStandIns standIns: BarStandIns {}
    readonly property BarItems items: BarItems {
        locked: false
        connector: placesEditor.connector
        ends: placesEditor.layout.ends
    }
    readonly property Item stage: barStage
    readonly property BarLayout layout: barPlaces.layout
    readonly property real least: layout.implicitWidth
    readonly property real roomiest: band.width / Tokens.barPreviewLeastFit
    readonly property real barWidth: Math.max(least, Math.min(Screen.width, roomiest))
    readonly property real fitNow: band.width > 0 ? Math.min(1, band.width / barWidth) : 1
    property real fit: 1
    Binding on fit {
        when: placesEditor.carriedId === ""
        value: placesEditor.fitNow
        restoreMode: Binding.RestoreNone
    }
    readonly property real stageWidth: band.width / fit
    readonly property var boxes: layout.slots
    readonly property var centres: {
        const found = {}
        for (const id in boxes)
            found[id] = boxes[id].x + boxes[id].width / 2
        return found
    }

    property string carriedId
    property real carriedX: 0
    property real aimedCentre: 0
    property bool aimed: false
    property var liftedFrom: null
    property string pressedId
    property string landingId
    property var expected: null
    property int asking: 0
    property string refused
    property bool overTray: false
    property bool entering: false
    property string trayPressedId
    property string trayId
    property point trayHand
    property var hidden: []
    property var leavers: []
    property string poppedId

    readonly property var stripHints: ({
        left: "Workspaces at the left: everything else comes together at the right.",
        middle: "Workspaces in the middle: the other items sit either side.",
        right: "Workspaces at the right: everything else comes together at the left."
    })
    readonly property string hint: carriedId === "" ? (trayId === "" ? "Drag items between the bar and here" : "Drag it up onto the bar.")
        : overTray ? "Let go to take it off the bar."
        : carriedId === "notifications" ? "The Mars logo stays at an end of the bar."
        : carriedId === "workspaces" ? stripHints[bar.workspaces] ?? ""
        : bar.workspaces === "middle" ? "Any order. Across the workspaces changes its side."
        : "Any order."

    function boxOf(id: string): var {
        return boxes[id] ?? Qt.rect(0, 0, 0, 0)
    }
    function ask(change: var, then: var): void {
        const from = expected ?? bar
        const text = JSON.stringify(change)
        if (!moves.differs(change, from) || text === refused) {
            if (then)
                then(false)
            return
        }
        refused = ""
        expected = Object.assign({ workspaces: from.workspaces, logo: from.logo, items: from.items, off: from.off ?? [] }, change)
        asking++
        run("bar.set", change, ok => {
            if (!ok)
                placesEditor.refused = text
            placesEditor.asking--
            if (placesEditor.asking === 0)
                placesEditor.expected = null
            if (then)
                then(ok)
        })
    }
    function recarry(): void {
        if (aimed && !overTray)
            carry(aimedCentre)
    }

    function lift(id: string, from: var): void {
        carriedId = id
        aimed = false
        refused = ""
        liftedFrom = from
    }
    function carry(centre: real): void {
        if (carriedId === "")
            return
        const width = boxOf(carriedId).width
        aimedCentre = centre
        aimed = true
        carriedX = moves.held(centre - width / 2, moves.limits(carriedId, bar, boxes, stageWidth), Tokens.barHeight)
        layout.hold(carriedId, carriedX)
        ask(moves.changeAt(carriedId, carriedX, width, bar, centres, stageWidth), null)
    }
    function drop(): void {
        const speed = pointer.carrying ? pointer.speed().x : 0
        pointer.release()
        pressedId = ""
        if (carriedId === "")
            return
        const id = carriedId
        const removing = overTray
        if (!removing) {
            landingId = id
            layout.letGo(id, speed)
        }
        aimed = false
        liftedFrom = null
        carriedId = ""
        overTray = false
        if (removing)
            takeOff(id, carriedX)
    }
    function cancel(): void {
        overTray = false
        if (liftedFrom)
            ask(liftedFrom, null)
        drop()
        endTray()
    }
    function leave(id: string, left: real): void {
        const face = standIns.chipOf(id)
        const centre = barStage.mapToItem(placesEditor, left + boxOf(id).width / 2, Tokens.barHeight / 2)
        leavers = leavers.concat({ id: id, name: face.name, glyph: face.glyph, x: centre.x, y: centre.y })
    }
    function takeOff(id: string, left: real): void {
        if (!moves.removable(id))
            return
        hidden = hidden.concat(id)
        poppedId = id
        leave(id, left)
        ask(moves.takenOff(id, expected ?? bar), ok => {
            placesEditor.hidden = placesEditor.hidden.filter(other => other !== id)
            if (ok)
                return
            placesEditor.leavers = placesEditor.leavers.filter(other => other.id !== id)
            placesEditor.layout.letGo(id, 0)
        })
        if (!byKeys)
            forceActiveFocus()
    }
    function putOn(id: string): void {
        ask(moves.putOn(id, expected ?? bar), null)
        if (!byKeys)
            forceActiveFocus()
    }
    function step(id: string, way: int): void {
        ask(moves.stepped(id, way, expected ?? bar), null)
    }

    function grab(id: string, x: real, y: real, from: real): void {
        pressedId = id
        pointer.press(Qt.point(x, y), Qt.point(from, y))
        placesEditor.forceActiveFocus()
    }
    function pull(x: real, y: real): void {
        if (!pointer.move(Qt.point(x, y)))
            return
        if (carriedId === "")
            lift(pressedId, moves.choiceOf(pressedId, expected ?? bar))
        overTray = moves.removable(carriedId) && overTrayAt(barStage.mapToItem(placesEditor, x, y))
        if (!overTray)
            carry(pointer.at.x + boxOf(carriedId).width / 2)
    }

    function overTrayAt(at: point): bool {
        return tray.contains(tray.mapFromItem(placesEditor, at.x, at.y))
    }
    function grabFromTray(id: string, at: point, origin: point): void {
        trayPressedId = id
        trayPointer.press(at, origin)
        forceActiveFocus()
    }
    function pullFromTray(at: point): void {
        if (trayPressedId === "")
            return
        trayHand = at
        if (carriedId === trayPressedId) {
            const onStage = barStage.mapFromItem(placesEditor, at.x, at.y)
            pull(onStage.x, onStage.y)
            return
        }
        if (!trayPointer.move(at))
            return
        trayId = trayPressedId
        if (!entering && at.y <= band.y + band.height)
            enterBar()
    }
    function enterBar(): void {
        entering = true
        const before = expected ?? bar
        liftedFrom = moves.offOf(before)
        ask(moves.putOn(trayId, before), null)
    }
    function finishEntering(): void {
        entering = false
        const onStage = barStage.mapFromItem(placesEditor, trayHand.x, trayHand.y)
        pointer.press(onStage, Qt.point(onStage.x - boxOf(trayId).width / 2, onStage.y))
        pressedId = trayId
        lift(trayId, liftedFrom)
        carry(onStage.x)
    }
    function dropFromTray(): void {
        const id = trayPressedId
        if (id === "")
            return
        const moved = trayPointer.carrying
        const carrying = carriedId === id
        endTray()
        if (carrying)
            drop()
        else if (!moved)
            putOn(id)
    }
    function endTray(): void {
        trayPointer.release()
        trayPressedId = ""
        trayId = ""
        entering = false
        syncTray()
    }
    function syncTray(): void {
        const wanted = bar.off ?? []
        const kept = []
        for (let at = trayModel.count - 1; at >= 0; --at) {
            const id = trayModel.get(at).itemId
            if (wanted.includes(id) || id === trayId)
                kept.push(id)
            else
                trayModel.remove(at)
        }
        for (const id of wanted.filter(id => !kept.includes(id))) {
            const chip = standIns.chipOf(id)
            trayModel.append({ itemId: id, name: chip.name, glyph: chip.glyph })
        }
    }

    onBarChanged: syncTray()
    Component.onCompleted: syncTray()
    onBoxesChanged: {
        if (entering && boxes[trayId])
            finishEntering()
        Qt.callLater(placesEditor.recarry)
    }

    Keys.onEscapePressed: event => {
        event.accepted = carriedId !== "" || trayId !== ""
        if (carriedId !== "")
            cancel()
        else
            endTray()
    }

    implicitHeight: tray.y + tray.height + Tokens.pad

    BarMoves { id: moves }
    ListModel { id: trayModel }
    Carry { id: pointer }
    Carry { id: trayPointer }
    Topic { id: wallpaperTopic; name: "wallpaper" }

    RoundedLayer {
        id: band
        x: Tokens.pad
        y: Tokens.pad
        width: placesEditor.width - 2 * Tokens.pad
        height: Math.ceil(Tokens.barHeight * placesEditor.fit * Tokens.barPreviewRows)

        WallpaperPicture {
            id: picture
            x: Math.round((band.width - width) / 2)
            width: Math.max(band.width, Math.round(Screen.width * placesEditor.fit))
            height: Math.round(width / placesEditor.screenAspect)
            wallpaper: wallpaperTopic.data
        }

        PreviewStage {
            id: barStage
            width: placesEditor.stageWidth
            height: band.height / placesEditor.fit
            scale: placesEditor.fit
            transformOrigin: Item.TopLeft
            sharpness: Math.max(1, placesEditor.fit * Shell.devicePixelRatio(placesEditor))
            layer.enabled: placesEditor.fit < 1
            PixelSnap.active: layer.enabled

            BarPlaces {
                id: barPlaces
                width: barStage.width
                places: placesEditor.places
                shape: placesEditor.bar.shape ?? ""
                solid: placesEditor.bar.solid ?? false
                backdrop: picture
                backdropArea: Qt.rect(-picture.x, 0, barPlaces.width * placesEditor.fit, barPlaces.height * placesEditor.fit)
                piece: BarPiece {
                    editor: placesEditor
                }

                LandingSlot {
                    id: slot
                    property rect box
                    x: slotX.value
                    y: Math.round((Tokens.barHeight - height) / 2)
                    width: box.width
                    height: Tokens.barModuleHeight
                    shown: placesEditor.carriedId !== ""
                    onShownChanged: if (shown) slotX.jump(placesEditor.boxOf(placesEditor.carriedId).x)
                    Binding on box {
                        when: placesEditor.carriedId !== ""
                        value: placesEditor.boxOf(placesEditor.carriedId)
                        restoreMode: Binding.RestoreNone
                    }
                    Spring { id: slotX; feel: Feels.track; target: slot.box.x }
                }
            }
        }
    }

    Connections {
        target: placesEditor.layout
        function onSettled(key: string): void {
            if (key === placesEditor.landingId)
                placesEditor.landingId = ""
        }
    }

    BarTray {
        id: tray
        x: Tokens.pad
        y: band.y + band.height + Tokens.pad
        width: placesEditor.width - 2 * Tokens.pad
        frame: placesEditor
        hint: placesEditor.hint
        chips: trayModel
        targeting: placesEditor.carriedId !== "" && moves.removable(placesEditor.carriedId)
        hovered: placesEditor.overTray
        heldId: placesEditor.trayId
        poppedId: placesEditor.poppedId
        onGrabbed: (id, at, origin) => placesEditor.grabFromTray(id, at, origin)
        onDragged: at => placesEditor.pullFromTray(at)
        onDropped: placesEditor.dropFromTray()
        onActivated: id => placesEditor.putOn(id)
        onPopped: placesEditor.poppedId = ""
    }

    BarTrayChip {
        readonly property var face: placesEditor.standIns.chipOf(placesEditor.trayId)
        x: trayPointer.at.x
        y: trayPointer.at.y
        z: 1
        visible: placesEditor.trayId !== "" && placesEditor.carriedId !== placesEditor.trayId
        inert: true
        lifted: true
        text: face.name
        glyph: face.glyph
    }

    Repeater {
        model: placesEditor.leavers
        BarLeavingChip {
            id: leaver
            required property var modelData
            z: 1
            text: modelData.name
            glyph: modelData.glyph
            from: Qt.point(modelData.x, modelData.y)
            to: Qt.point(tray.x + tray.width / 2, tray.y + tray.height / 2)
            onGone: placesEditor.leavers = placesEditor.leavers.filter(other => other.id !== leaver.modelData.id)
        }
    }
}
