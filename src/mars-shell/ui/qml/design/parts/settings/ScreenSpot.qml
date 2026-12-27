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
    readonly property bool follows: !isDevice && thing.use === "mirror" && stage.mainSpot !== null && stage.mainSpot !== spot
    property bool landed: false
    property bool stepping: false
    property int moves: 0
    readonly property string keysWords: !movable ? "" : stepping ? "Enter to place it, Esc to undo" : "Arrow keys move it"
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
            sendTo(at)
        }
        px.speed = speed.x
        py.speed = speed.y
    }
    function step(across: int, down: int): void {
        const at = stage.beside(thingId, landed ? landing : Qt.point(thing.x, thing.y), across, down)
        if (at.x === thing.x && at.y === thing.y) {
            takeBack()
            return
        }
        ++moves
        landing = at
        landed = true
        stepping = true
    }
    function putDown(): void {
        stepping = false
        sendTo(landing)
    }
    function sendTo(at: point): void {
        const move = ++moves
        landing = at
        landed = true
        stage.placed(thingId, at, () => {
            if (move === spot.moves)
                spot.landed = false
        })
    }
    function takeBack(): void {
        if (!stepping)
            return
        stepping = false
        landed = false
    }
    function restIfStill(): void {
        if (!px.running && !py.running)
            thrown = false
    }

    activeFocusOnTab: isLit
    Accessible.role: Accessible.RadioButton
    Accessible.name: thing.label
    Accessible.description: keysWords
    Accessible.checkable: true
    Accessible.checked: stage.picked === thingId
    Accessible.onPressAction: stage.chose(thingId)
    Keys.onPressed: event => {
        const across = event.key === Qt.Key_Left ? -1 : event.key === Qt.Key_Right ? 1 : 0
        const down = event.key === Qt.Key_Up ? -1 : event.key === Qt.Key_Down ? 1 : 0
        if (ListKeys.activates(event))
            stepping ? putDown() : stage.chose(thingId)
        else if (movable && !carry.pressed && (across !== 0 || down !== 0))
            step(across, down)
        else if (stepping && event.key === Qt.Key_Escape)
            takeBack()
        else
            return
        event.accepted = true
    }
    onActiveFocusChanged: {
        if (activeFocus) {
            stage.keyed = spot
            return
        }
        takeBack()
        if (stage.keyed === spot)
            stage.keyed = null
    }

    x: place.x
    y: place.y
    width: place.width
    height: place.height
    z: held || thrown ? 3 : thing.use === "mirror" ? 0 : 1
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

    Spring { id: px; feel: spot.thrown ? Feels.arrive : Feels.glide; target: spot.held ? spot.carry.at.x : spot.place.x; onSettled: spot.restIfStill() }
    Spring { id: py; feel: spot.thrown ? Feels.arrive : Feels.glide; target: spot.held ? spot.carry.at.y : spot.place.y; onSettled: spot.restIfStill() }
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
        aimed: spot.activeFocus || spot.stage.aimed === spot.thingId
        lifted: spot.held
        dimmed: spot.thing.use === "mirror"
        shown: spot.isLit
        device: spot.isDevice
        screen: spot.isDevice ? spot.thing.screen ?? null : null
        face: spot.isDevice ? spot.thing.face ?? null : null
    }

    Txt {
        readonly property point spare: visible ? spot.stage.clearBeside(spot.thingId, spot.place, implicitWidth, implicitHeight) : Qt.point(0, 0)
        visible: tile.visible && spot.thing.use !== "mirror" && spot.thing.label !== "" && spot.width < Tokens.tileNameLeast
        x: spare.x
        y: spare.y
        role: "caption"
        text: spot.thing.label
    }

    MouseArea {
        anchors.centerIn: parent
        width: Math.max(parent.width, Tokens.arrangementGrabLeast)
        height: Math.max(parent.height, Tokens.arrangementGrabLeast)
        enabled: spot.isLit
        preventStealing: true
        cursorShape: enabled ? Qt.PointingHandCursor : undefined
        onPressed: mouse => {
            spot.stage.keyed?.takeBack()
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
