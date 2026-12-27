pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: expand

    property Component page
    property Item behind
    readonly property ExpandPage pageItem: pageLoader.item as ExpandPage
    readonly property real at: travel.value
    readonly property bool moving: travel.running || backStroke.holding
    readonly property bool flying: shown && !fades && (moving || travel.value < 1)
    readonly property bool fades: Tokens.reducedMotion || source === null
    signal opened()
    signal closed()

    readonly property real ghostGoneAt: 0.35
    readonly property real behindGoneAt: 0.6
    readonly property real sideShare: 0.15
    readonly property real pullShare: 0.9
    readonly property real closeShare: 0.35
    readonly property real flick: 900

    property Item source
    property list<Item> sourceParts
    property real sourceCorner: 0
    property rect sourceRect
    property bool prepared: false
    property bool shown: false
    property bool leaving: false
    property real pulled: 0

    readonly property list<Item> pageParts: pageItem?.parts ?? []
    readonly property real ghostShown: Tokens.unit(1 - at / ghostGoneAt)
    readonly property real grown: fades ? 1 : at
    readonly property real pullSpan: Math.max(1, pullShare * width)
    readonly property rect box: Qt.rect(sourceRect.x * (1 - grown), sourceRect.y * (1 - grown),
                                        sourceRect.width + (width - sourceRect.width) * grown,
                                        sourceRect.height + (height - sourceRect.height) * grown)
    readonly property point pageShift: Qt.point(sideShare * sourceRect.x * (1 - grown), sourceRect.y * (1 - grown))
    readonly property real ghostScale: sourceRect.width > 0 ? box.width / sourceRect.width : 1

    clip: flying

    function prepare(item: Item, parts: list<Item>, corner: real): void {
        if (shown && !leaving)
            return
        if (leaving)
            forget()
        source = item
        sourceParts = parts
        sourceCorner = corner
        prepared = true
    }

    function open(): void {
        if (shown) {
            travel.feel = fades ? Feels.fade : Feels.fit
            travel.target = 1
            return
        }
        prepared = true
        launch.running = true
    }

    function stepBack(): bool {
        launch.running = false
        if (leaving)
            return false
        if (!shown) {
            forget()
            return false
        }
        close()
        return true
    }

    function leave(): void {
        launch.running = false
        if (!shown) {
            forget()
            return
        }
        leaving = true
        travel.stop()
        staying.target = 0
    }

    function rectOf(item: Item, frame: Item): rect {
        return frame.mapFromItem(item, 0, 0, item.width, item.height)
    }

    function measure(): void {
        if (source)
            sourceRect = rectOf(source, expand)
        for (let i = 0; i < flights.count; ++i)
            (flights.itemAt(i) as PartFlight).measure()
        ghostPicture.scheduleUpdate()
    }

    function toTop(): void {
        const list = pageItem?.scroller ?? null
        if (list)
            list.contentY = list.originY - list.topMargin
    }

    function start(): void {
        shown = true
        measure()
        travel.feel = fades ? Feels.fade : Feels.fit
        travel.target = 1
    }

    function close(): void {
        toTop()
        measure()
        const closedAlready = !travel.running && travel.value === 0
        travel.feel = fades ? Feels.fade : Feels.leave
        travel.target = 0
        if (closedAlready)
            landed()
    }

    function forget(): void {
        shown = false
        prepared = false
        leaving = false
        travel.jump(0)
        staying.jump(1)
        source = null
        sourceParts = []
    }

    function landed(): void {
        if (travel.target === 1) {
            opened()
            return
        }
        forget()
        closed()
    }

    function faded(): void {
        forget()
        closed()
    }

    function hold(): void {
        toTop()
        measure()
        travel.stop()
        pulled = (1 - travel.value) * pullSpan
    }

    function pull(dx: real): void {
        pulled = Math.max(0, Math.min(pullSpan, pulled + dx))
        travel.jump(1 - pulled / pullSpan)
    }

    function letGo(speed: real): void {
        const far = pulled / pullSpan > closeShare
        travel.speed = -speed / pullSpan
        if (speed > flick || (far && speed > -flick)) {
            close()
            return
        }
        travel.feel = Feels.glide
        travel.target = 1
    }

    Spring {
        id: travel
        essential: true
        feel: Feels.fit
        onSettled: expand.landed()
    }
    Spring {
        id: staying
        feel: Feels.fade
        target: 1
        onSettled: expand.faded()
    }
    FrameTicker {
        id: launch
        onTick: {
            running = false
            expand.start()
        }
    }

    Binding {
        target: expand.behind
        property: "opacity"
        value: expand.fades ? 1 - Tokens.unit(expand.at) : Tokens.unit(1 - expand.at / expand.behindGoneAt)
        when: expand.shown && !expand.leaving && expand.behind !== null
    }

    ShaderEffectSource {
        id: ghostPicture
        sourceItem: expand.source
        live: false
        visible: false
    }

    Item {
        id: sheet
        anchors.fill: parent
        visible: expand.shown
        enabled: !expand.leaving
        opacity: (expand.fades ? Tokens.unit(expand.at) : 1) * staying.value
        layer.enabled: expand.flying
        layer.effect: ShaderEffect {
            property size size: Qt.size(sheet.width, sheet.height)
            property point boxCentre: Qt.point(expand.box.x + expand.box.width / 2, expand.box.y + expand.box.height / 2)
            property point boxHalf: Qt.point(expand.box.width / 2, expand.box.height / 2)
            property real boxCorner: Math.max(0, expand.sourceCorner * (1 - expand.grown))
            property point pageShift: expand.pageShift
            property size ghostSize: Qt.size(expand.box.width, expand.sourceRect.height * expand.ghostScale)
            property real ghostOpacity: expand.flying && expand.source !== null ? expand.ghostShown : 0
            property var ghost: ghostPicture
            fragmentShader: "qrc:/shaders/expand.frag.qsb"
        }

        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            hoverEnabled: true
            onWheel: event => event.accepted = true
        }

        Item {
            id: pageBody
            width: sheet.width
            height: sheet.height

            Loader {
                id: pageLoader
                anchors.fill: parent
                active: expand.prepared
                sourceComponent: expand.page
            }
        }
    }

    Repeater {
        id: flights
        model: expand.sourceParts.length

        PartFlight {
            id: flight
            required property int index
            at: expand.at
            fromShown: expand.ghostShown
            sourceFrame: expand
            pageFrame: pageBody
            from: expand.sourceParts[flight.index] ?? null
            to: expand.pageParts[flight.index] ?? null
            visible: expand.flying && flight.paired
            opacity: staying.value
        }
    }

    SidewaysStroke {
        id: backStroke
        anchors.fill: parent
        over: pageBody
        enabled: expand.shown && !expand.leaving
        onBegan: expand.hold()
        onMoved: dx => expand.pull(dx)
        onEnded: speed => expand.letGo(speed)
    }
}
