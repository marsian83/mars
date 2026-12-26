pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: picture

    required property var wallpaper
    readonly property url source: Tokens.wallpaperUrl(wallpaper)
    readonly property url depthMapSource: Tokens.depthMapUrl(wallpaper)
    property list<string> colours: []
    property bool recolour: false
    property real strength: Tokens.recolourStrength
    property real radius: 0
    property real darken: (wallpaper?.darken ?? 0) / 100
    property real blur: (wallpaper?.blur ?? 0) / 100
    property DepthPose parallax: null
    property string output: ""
    readonly property OutputPixels outputPixels: OutputPixels { output: picture.output }
    readonly property bool sized: output === "" || outputPixels.known
    readonly property bool ready: shownUrl.toString() !== ""
    readonly property bool settled: !fading && incoming.source.toString() === ""

    property url shownUrl
    property bool fading: false
    property bool frontIsA: true
    readonly property RecolouredPicture current: frontIsA ? slotA : slotB
    readonly property RecolouredPicture incoming: frontIsA ? slotB : slotA

    function load(): void {
        if (fading || source === shownUrl && incoming.source.toString() === "")
            return
        show(incoming)
    }
    function show(slot: RecolouredPicture): void {
        slot.source = source
        slot.depthMapSource = depthMapSource
    }
    function empty(slot: RecolouredPicture): void {
        slot.source = ""
        slot.depthMapSource = ""
    }
    function followDepthMap(): void {
        for (const slot of [slotA, slotB])
            if (slot.source === source)
                slot.depthMapSource = depthMapSource
    }
    function arrived(slot: RecolouredPicture): void {
        if (slot !== incoming)
            return
        if (slot.status === Image.Error) {
            Qt.callLater(() => {
                if (slot === picture.incoming && slot.status === Image.Error)
                    picture.empty(slot)
            })
            return
        }
        if (slot.status !== Image.Ready)
            return
        if (slot.source !== source) {
            show(slot)
            return
        }
        if (!ready) {
            swap()
            return
        }
        fading = true
        blend.jump(0)
        blend.target = 1
    }
    function swap(): void {
        empty(current)
        frontIsA = !frontIsA
        shownUrl = current.source
        fading = false
        blend.jump(0)
        load()
    }

    onSourceChanged: load()
    onDepthMapSourceChanged: followDepthMap()
    Component.onCompleted: load()

    Spring {
        id: blend
        feel: Tokens.wallpaperFeel
        onValueChanged: if (picture.fading && value >= 1) picture.swap()
    }

    RecolouredPicture {
        id: slotA
        anchors.fill: parent
        z: picture.frontIsA ? 0 : 1
        opacity: picture.frontIsA ? 1 : blend.value
        visible: source.toString() !== "" && (picture.frontIsA ? picture.ready : picture.fading)
        radius: picture.radius
        bare: true
        shared: true
        colours: picture.colours
        recolour: picture.recolour
        strength: picture.strength
        parallax: picture.parallax
        darken: picture.darken
        blur: picture.blur
        pixelSize: picture.outputPixels.size
        load: picture.sized
        onStatusChanged: picture.arrived(slotA)
    }
    RecolouredPicture {
        id: slotB
        anchors.fill: parent
        z: picture.frontIsA ? 1 : 0
        opacity: picture.frontIsA ? blend.value : 1
        visible: source.toString() !== "" && (picture.frontIsA ? picture.fading : picture.ready)
        radius: picture.radius
        bare: true
        shared: true
        colours: picture.colours
        recolour: picture.recolour
        strength: picture.strength
        parallax: picture.parallax
        darken: picture.darken
        blur: picture.blur
        pixelSize: picture.outputPixels.size
        load: picture.sized
        onStatusChanged: picture.arrived(slotB)
    }
}
