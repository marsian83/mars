pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: stage

    required property var devices
    required property string chosen
    readonly property int calmMost: 3
    readonly property bool crowded: devices.length > calmMost
    readonly property real pictureHeight: crowded ? 104 : 150
    readonly property real calmCell: 196
    readonly property real leastCell: 128
    readonly property real cutShare: 0.55
    readonly property real sameCellShare: 0.01
    readonly property real side: 16
    readonly property real above: 16
    readonly property real below: 14
    readonly property real tileHeight: row.implicitHeight
    readonly property real room: Math.max(leastCell, width - 2 * side - pairTile.width - Tokens.gap)
    readonly property bool scrolls: devices.length * leastCell > room
    readonly property real wholeCells: Math.max(1, Math.floor(room / leastCell - cutShare))
    readonly property real cell: scrolls ? room / (wholeCells + cutShare) : Math.min(calmCell, room / Math.max(1, devices.length))
    readonly property real most: Math.max(0, devices.length * cell - shown.width)
    signal chose(string key)
    signal pairAsked()

    implicitHeight: above + tileHeight + (scrolls ? bar.height : 0) + below

    function slideTo(x: real): void {
        if (!slide.running)
            slide.jump(view.contentX)
        slide.target = Math.max(0, Math.min(most, x))
    }
    function slideBy(cells: int): void {
        const from = (slide.running ? slide.target : view.contentX) / cell
        const whole = Math.round(from)
        const onCell = Math.abs(from - whole) < sameCellShare
        const start = onCell ? whole : cells < 0 ? Math.ceil(from) : Math.floor(from)
        slideTo((start + cells) * cell)
    }
    function settle(): void {
        const onCell = Math.round(view.contentX / cell) * cell
        const nearerEnd = most - view.contentX < Math.abs(onCell - view.contentX)
        slideTo(nearerEnd ? most : onCell)
    }
    function show(index: int): void {
        const left = index * cell
        const from = slide.running ? slide.target : view.contentX
        if (left < from + (wholeCells > 1 ? cell : 0))
            slideTo(wholeCells > 1 ? left - cell : left)
        else if (left + cell > from + view.width)
            slideTo(Math.ceil((left + cell - view.width) / cell) * cell)
    }
    function showChosen(): void {
        const index = devices.findIndex(device => device.key === chosen)
        if (scrolls && index >= 0)
            show(index)
    }
    function followOrder(): void {
        order.follow(devices.map(device => device.key))
    }

    onChosenChanged: Qt.callLater(stage.showChosen)
    onDevicesChanged: followOrder()
    Component.onCompleted: followOrder()
    KeyOrder { id: order }

    onMostChanged: {
        slide.stop()
        view.contentX = Math.min(view.contentX, most)
        settle()
    }

    Spring {
        id: slide
        feel: Feels.glide
        onValueChanged: if (running) view.contentX = Math.max(0, Math.min(stage.most, value))
    }

    Item {
        id: shown
        x: (stage.width - width - Tokens.gap - pairTile.width) / 2
        y: stage.above
        width: stage.scrolls ? stage.room : stage.cell * stage.devices.length
        height: stage.tileHeight
        layer.enabled: stage.scrolls
        PixelSnap.active: layer.enabled
        layer.effect: ShaderEffect {
            property real span: shown.width
            property real leftFade: stage.cutShare * stage.cell
            property real rightFade: leftFade
            property real leftAlpha: 1 - Tokens.unit(view.contentX / leftFade)
            property real rightAlpha: 1 - Tokens.unit((stage.most - view.contentX) / rightFade)
            fragmentShader: "qrc:/shaders/fadeends.frag.qsb"
        }

        Flickable {
            id: view
            anchors.fill: parent
            clip: stage.scrolls
            contentWidth: stage.devices.length * stage.cell
            contentHeight: height
            boundsBehavior: Flickable.StopAtBounds
            flickableDirection: Flickable.HorizontalFlick
            interactive: stage.scrolls
            onMovementStarted: slide.stop()
            onMovementEnded: stage.settle()

            Row {
                id: row
                Repeater {
                    model: order
                    StageDevice {
                        id: device
                        required property string key
                        required property int index
                        readonly property var shownDevice: stage.devices.find(each => each.key === key) ?? ({})
                        objectName: "link.device." + name
                        width: stage.cell
                        pictureHeight: stage.pictureHeight
                        name: shownDevice.name ?? ""
                        status: shownDevice.status ?? ""
                        connected: !!shownDevice.link
                        looking: shownDevice.look === "looking"
                        ringing: shownDevice.ring === "ringing"
                        chosen: key === stage.chosen
                        screen: shownDevice.screen ?? null
                        face: shownDevice.face ?? null
                        onClicked: stage.chose(key)
                        onActiveFocusChanged: if (activeFocus) stage.show(index)
                    }
                }
            }
            WheelHandler {
                property real turned: 0
                enabled: stage.scrolls
                acceptedDevices: PointerDevice.Mouse
                orientation: Qt.Vertical
                onWheel: event => {
                    turned += event.angleDelta.y
                    const notches = Math.trunc(turned / Tokens.wheelNotch)
                    if (notches === 0)
                        return
                    turned -= notches * Tokens.wheelNotch
                    stage.slideBy(-notches)
                }
            }
        }
    }
    PairTile {
        id: pairTile
        objectName: "link.pair"
        x: shown.x + shown.width + Tokens.gap
        y: stage.above
        height: stage.tileHeight
        pictureHeight: stage.pictureHeight
        onClicked: stage.pairAsked()
    }
    SidewaysBar {
        id: bar
        objectName: "link.scrollbar"
        x: shown.x
        y: shown.y + shown.height + (stage.below - height + bar.line) / 2
        width: shown.width
        flickable: view
        accessibleName: "Scroll devices"
        onScrolled: contentX => {
            slide.stop()
            view.contentX = contentX
        }
        onPageAsked: direction => stage.slideBy(direction * stage.wholeCells)
        onReleased: stage.settle()
    }
}
