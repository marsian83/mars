pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: spot

    required property string thingId
    required property ScreenStage stage
    required property Carry carry
    required property Carry barCarry
    required property Snap snap
    signal carryMoved()
    signal barMoved(point at)

    readonly property var device: stage.devices.find(entry => entry.id === thingId) ?? null
    readonly property bool isDevice: device !== null
    readonly property var thing: device ?? stage.things.find(entry => entry.id === thingId) ?? ({ use: "off", x: 0, y: 0, width: 1, height: 1, label: "" })
    readonly property bool isLit: isDevice || thing.use !== "off"
    readonly property bool isMain: !isDevice && thing.use === "main"
    readonly property bool movable: isDevice || (stage.screensSeveral && (isMain || thing.use === "extend"))
    readonly property bool held: stage.carriedId === thingId && carry.carrying
    readonly property bool moving: held || thrown || landed
    readonly property bool rides: isDevice && stage.riders.includes(thingId) && stage.carriedSpot !== null && stage.carriedSpot.moving
    readonly property real rideX: rides ? stage.carriedSpot.drawnX + stage.shown(thing).x - stage.shown(stage.carriedThing).x : 0
    readonly property real rideY: rides ? stage.carriedSpot.drawnY + stage.shown(thing).y - stage.shown(stage.carriedThing).y : 0
    readonly property bool follows: !isDevice && thing.use === "mirror" && stage.mainSpot !== null && stage.mainSpot !== spot
    property bool landed: false
    property point landing
    property bool thrown: false
    property bool placedOnce: false
    readonly property rect place: landed ? stage.drawn(landing.x, landing.y, thing) : stage.shown(thing)
    readonly property real drawnX: follows ? stage.mainSpot.drawnX + Tokens.mirrorOffset : px.value
    readonly property real drawnY: follows ? stage.mainSpot.drawnY + Tokens.mirrorOffset : py.value
    readonly property real drawnWidth: follows ? stage.mainSpot.drawnWidth : pw.value
    readonly property real drawnHeight: follows ? stage.mainSpot.drawnHeight : ph.value

    function jumpToPlace(): void {
        placedOnce = place.width > 0
        px.jump(place.x)
        py.jump(place.y)
        pw.jump(place.width)
        ph.jump(place.height)
    }
    function letGo(): void {
        const carried = carry.carrying
        const speed = carry.speed()
        const at = snap.landing
        carry.release()
        if (!carried)
            return
        thrown = true
        if (at.x !== thing.x || at.y !== thing.y) {
            landing = at
            landed = true
            stage.placed(thing.id, at, () => spot.landed = false)
        }
        px.speed = speed.x
        py.speed = speed.y
    }
    function restIfStill(): void {
        if (!px.running && !py.running)
            thrown = false
    }

    x: place.x
    y: place.y
    width: place.width
    height: place.height
    z: held || thrown ? 3 : rides && (stage.carriedSpot.held || stage.carriedSpot.thrown) ? 2 : thing.use === "mirror" ? 0 : 1
    transform: [
        Scale {
            xScale: spot.place.width > 0 ? spot.drawnWidth / spot.place.width : 1
            yScale: spot.place.height > 0 ? spot.drawnHeight / spot.place.height : 1
        },
        Translate {
            x: spot.drawnX - spot.place.x
            y: spot.drawnY - spot.place.y
        }
    ]

    Spring { id: px; feel: spot.thrown ? Tokens.springy(Feels.arrive) : Feels.glide; target: spot.held ? spot.carry.at.x : spot.rides ? spot.rideX : spot.place.x; onSettled: spot.restIfStill() }
    Spring { id: py; feel: spot.thrown ? Tokens.springy(Feels.arrive) : Feels.glide; target: spot.held ? spot.carry.at.y : spot.rides ? spot.rideY : spot.place.y; onSettled: spot.restIfStill() }
    Spring { id: pw; feel: Feels.glide; target: spot.place.width }
    Spring { id: ph; feel: Feels.glide; target: spot.place.height }

    Component.onCompleted: {
        stage.spotsById[thingId] = spot
        jumpToPlace()
        if (isMain)
            stage.mainSpot = spot
        if (stage.ready && isLit)
            tile.arrive()
    }
    Component.onDestruction: {
        if (stage.spotsById[thingId] === spot)
            delete stage.spotsById[thingId]
        if (stage.mainSpot === spot)
            stage.mainSpot = null
    }
    onPlaceChanged: if (!placedOnce) jumpToPlace()
    onIsLitChanged: if (isLit) jumpToPlace()
    onIsMainChanged: if (isMain) stage.mainSpot = spot
    onRideXChanged: if (rides) px.jump(rideX)
    onRideYChanged: if (rides) py.jump(rideY)
    onFollowsChanged: {
        if (follows)
            return
        px.jump(drawnX)
        py.jump(drawnY)
        pw.jump(drawnWidth)
        ph.jump(drawnHeight)
    }

    Connections {
        target: spot.carry
        enabled: spot.held
        function onAtChanged(): void {
            px.jump(spot.carry.at.x)
            py.jump(spot.carry.at.y)
        }
    }

    ScreenTile {
        id: tile
        anchors.fill: parent
        wallpaper: spot.stage.wallpaper
        aspect: spot.thing.width / spot.thing.height
        name: spot.thing.use === "mirror" ? "" : spot.thing.label
        barShare: spot.isMain ? Tokens.barHeight / spot.thing.height : 0
        chosen: spot.stage.lit > 1 && spot.stage.picked === spot.thingId
        aimed: spot.stage.aimed === spot.thingId
        lifted: spot.held || spot.rides && spot.stage.carriedSpot.held
        dimmed: spot.thing.use === "mirror"
        shown: spot.isLit
        device: spot.isDevice
        screen: spot.isDevice ? spot.thing.screen ?? null : null
        face: spot.isDevice ? spot.thing.face ?? null : null
    }

    MouseArea {
        anchors.fill: parent
        enabled: spot.isLit
        preventStealing: true
        cursorShape: enabled ? Qt.PointingHandCursor : undefined
        onPressed: mouse => {
            spot.stage.chose(spot.thingId)
            if (!spot.movable)
                return
            spot.stage.carriedId = spot.thingId
            spot.thrown = false
            spot.carry.press(mapToItem(spot.stage, mouse.x, mouse.y), Qt.point(spot.drawnX, spot.drawnY))
        }
        onPositionChanged: mouse => {
            if (spot.stage.carriedId !== spot.thingId)
                return
            const pointer = mapToItem(spot.stage, mouse.x, mouse.y)
            if (!spot.carry.pressed || !spot.carry.move(pointer))
                return
            spot.snap.held = spot.stage.logical(spot.carry.at)
            spot.carryMoved()
        }
        onReleased: if (spot.stage.carriedId === spot.thingId) spot.letGo()
        onCanceled: if (spot.stage.carriedId === spot.thingId) spot.letGo()
    }

    MouseArea {
        width: parent.width
        height: Tokens.barStripGrab
        enabled: spot.isMain && spot.stage.screensSeveral
        preventStealing: true
        cursorShape: enabled ? Qt.PointingHandCursor : undefined
        onPressed: mouse => {
            const at = mapToItem(spot.stage, mouse.x, mouse.y)
            spot.stage.barFrom = spot.thingId
            spot.stage.ghostHoming = false
            spot.barCarry.press(at, at)
            spot.barMoved(at)
        }
        onPositionChanged: mouse => {
            if (!spot.barCarry.move(mapToItem(spot.stage, mouse.x, mouse.y)))
                return
            spot.barMoved(spot.barCarry.at)
            spot.stage.aimed = spot.stage.extendedAt(spot.barCarry.at)
        }
        onReleased: {
            const carried = spot.barCarry.carrying
            const target = spot.stage.aimed
            spot.barCarry.release()
            spot.stage.aimed = ""
            if (!carried)
                return
            spot.stage.sendGhostHome(target)
            if (target !== "")
                spot.stage.madeMain(target)
        }
        onCanceled: {
            spot.barCarry.release()
            spot.stage.aimed = ""
            spot.stage.sendGhostHome("")
        }
    }
}
