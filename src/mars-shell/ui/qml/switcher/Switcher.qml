pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: panel

    required property Dock dock
    property bool isOpen: false
    property bool presented: false
    property QtObject drawnIn: null
    property string style: ""
    property string selected: ""
    property int pickedAt: -1
    property var pickedWindow: null
    property list<size> sizes: []
    readonly property alias windows: listed
    readonly property alias light: arriving.value
    readonly property alias capture: pictures.capture
    signal gone()

    name: `switcher-${style}`
    layer: LayerSurface.Overlay
    anchors: LayerSurface.AnchorTop | LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    exclusiveZone: -1
    keyboard: LayerSurface.KeyboardNone

    function open(args: var): void {
        if (args.length)
            send(args[0])
    }
    function close(): void {
        if (isOpen)
            finish()
    }

    function send(state: var): void {
        if (!state.open || !Core.connected) {
            close()
            return
        }
        const opening = !isOpen
        if (opening) {
            output = Shell.focusedOutput
            style = state.style
        }
        keep(state.windows)
        selected = state.selected
        findPicked()
        if (opening)
            begin()
        pictures.follow(selected)
    }

    function begin(): void {
        isOpen = true
        pictures.begin()
        shown = true
        presented = drawnIn !== null && drawnIn === window
    }

    function finish(): void {
        isOpen = false
        shown = false
        presented = false
        pictures.end()
        pickedAt = -1
        pickedWindow = null
        listed.clear()
        gone()
    }

    function placeOf(address: string): int {
        for (let i = 0; i < listed.count; ++i)
            if (listed.get(i).address === address)
                return i
        return -1
    }

    function findPicked(): void {
        pickedAt = placeOf(selected)
        pickedWindow = pickedAt >= 0 ? listed.get(pickedAt) : null
    }

    function keep(windows: var): void {
        const wanted = windows.map(window => window.address)
        for (let i = listed.count - 1; i >= 0; --i)
            if (!wanted.includes(listed.get(i).address))
                listed.remove(i)
        windows.forEach((window, at) => {
            const found = panel.placeOf(window.address)
            if (found < 0) {
                listed.insert(at, window)
                return
            }
            if (found !== at)
                listed.move(found, at, 1)
            listed.set(at, window)
        })
        sizes = windows.map(window => Qt.size(window.w, window.h))
    }

    function stillOf(at: int): WindowStill {
        return pictures.stillOf(at)
    }

    function act(verb: string, address: string): void {
        Core.call(`switcher.${verb}`, address !== "" ? { address: address } : {}, Core.logged(`switcher: ${verb}`))
    }

    onFirstFrame: {
        drawnIn = window
        presented = isOpen
    }

    Binding {
        target: panel.dock
        property: "covered"
        value: panel.isOpen && panel.presented && panel.style === "dock"
    }
    Connections {
        target: Core
        function onConnectedChanged(): void {
            if (!Core.connected)
                panel.close()
        }
    }

    ListModel { id: listed }

    SwitcherShade {
        anchors.fill: parent
        strength: panel.style === "orbit" ? Tokens.switcherOrbitShade : Tokens.switcherShade
        opacity: panel.light
    }
    Spring {
        id: arriving
        feel: Feels.fade
        target: panel.style !== "dock" || panel.presented ? 1 : 0
    }

    SwitcherStills {
        id: pictures
        windows: listed
    }

    Loader {
        id: chosen
        anchors.fill: parent
        active: panel.isOpen
        sourceComponent: panel.style === "orbit" ? orbit : panel.style === "pictures" ? tiles : slab
    }

    SwitcherPointer {
        anchors.fill: parent
        design: chosen.item as SwitcherDesign
        selected: panel.selected
        onPointed: address => panel.act("point", address)
        onPicked: address => panel.act("pick", address)
        onDismissed: panel.act("cancel", "")
    }

    Component { id: slab; SwitcherDock { switcher: panel } }
    Component { id: orbit; SwitcherOrbit { switcher: panel } }
    Component { id: tiles; SwitcherPictures { switcher: panel } }
}
