pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: popover

    property bool atEnd: true
    property point corner: Qt.point(atEnd ? 1 : 0, 0)
    property bool isOpen: false
    readonly property bool inUse: isOpen || shown
    property bool hangs: true
    property bool seenUntilGone: false
    property bool placing: false
    property bool contentReady: true
    property bool floating: false
    property real holdX: corner.x
    readonly property bool readyToAppear: !placing && contentReady
    readonly property int appearWaitMs: 100
    property var args: []
    default property alias card: entrance.content
    readonly property alias presence: entrance
    signal opening(var words)
    signal again(var words)
    signal closing()
    signal gone()
    signal keyPressed(var event)
    signal resized()

    layer: LayerSurface.Overlay
    anchors: LayerSurface.AnchorTop | LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    exclusiveZone: -1
    keyboard: LayerSurface.KeyboardExclusive
    leaving: !isOpen

    function toggle(a: var): void { isOpen ? close() : open(a) }
    function open(a: var): void {
        const words = a ? Array.from(a) : []
        args = words
        if (Shell.timing)
            Shell.log(`timing ${name} open ${Shell.now().toFixed(6)}`)
        if (Shell.trace)
            Shell.log(`${name}: open ${JSON.stringify(words)}`)
        if (isOpen) {
            again(words)
            return
        }
        isOpen = true
        if (hangs)
            HungPanels.opened(name)
        Shell.setShown(name, true)
        opening(words)
        if (shown || readyToAppear) {
            appear()
            return
        }
        appearWait.restart()
    }
    function placed(): void {
        placing = false
    }
    function appearOnceWaited(): void {
        if (isOpen && !shown)
            appear()
    }
    onReadyToAppearChanged: if (readyToAppear) appearOnceWaited()
    function appear(): void {
        appearWait.stop()
        shown = true
        hang()
        entrance.enter()
        scope.forceActiveFocus()
    }
    function close(): void {
        if (!isOpen)
            return
        isOpen = false
        placing = false
        appearWait.stop()
        Array.from(window?.contentItem.children ?? []).forEach(over => (over as MenuOverlay)?.leaveAsked())
        closing()
        if (!seenUntilGone)
            Shell.setShown(name, false)
        entrance.leave(() => {
            if (!popover.isOpen) {
                popover.shown = false
                if (popover.seenUntilGone)
                    Shell.setShown(popover.name, false)
                popover.gone()
            }
        })
    }

    function pressedOutside(output: string, button: int, x: real, y: real): void {
        const other = button === Qt.LeftButton ? Shell.panelAt(output, x, y) : ""
        close()
        if (other !== "" && other !== name)
            Shell.dispatch("open", other)
    }

    function rehang(): void {
        const wasX = entrance.x
        const wasWidth = hungWidth
        hang()
        const grown = hungWidth - wasWidth
        if (grown !== 0)
            holdX = Tokens.unit((wasX - entrance.x) / grown)
    }

    function reflow(): void {
        if (!isOpen || floating)
            return
        if (hangs)
            hang()
        else
            resized()
    }
    onSizeChanged: Qt.callLater(popover.reflow)

    property real hungWidth: 0
    function hang(): void {
        if (!hangs)
            return
        const span = Shell.iconSpan(screenName, name)
        const width = entrance.implicitWidth
        hungWidth = width
        atEnd = span.end
        if (!span.width || !width) {
            entrance.x = atEnd ? popover.width - Tokens.gap - width : Tokens.gap
            entrance.origin = corner
            return
        }
        const centre = span.left + span.width / 2
        const x = Math.max(Tokens.gap, Math.min(Math.round(centre - width / 2), Math.round(span.screen - width - Tokens.gap)))
        entrance.x = x
        entrance.origin = Qt.point(Math.min(1, Math.max(0, (span.aim - x) / width)), 0)
    }

    property Timer appearWait: Timer {
        interval: popover.appearWaitMs
        onTriggered: popover.appearOnceWaited()
    }

    property Connections otherHungPanels: Connections {
        target: HungPanels
        function onOpened(other: string): void {
            if (popover.hangs && !popover.floating && other !== popover.name)
                popover.close()
        }
    }

    property OtherScreens otherScreens: OtherScreens {
        active: popover.isOpen && !popover.floating
        name: `${popover.name}.elsewhere`
        here: popover.screenName
        onPressed: (output, button, x, y) => popover.pressedOutside(output, button, x, y)
    }

    MouseArea {
        width: popover.width
        height: popover.height
        acceptedButtons: Qt.AllButtons
        onPressed: mouse => popover.pressedOutside(popover.screenName, mouse.button, mouse.x, mouse.y)
    }

    FocusScope {
        id: scope
        width: popover.width
        height: popover.height
        focus: true
        Keys.onPressed: event => {
            popover.keyPressed(event)
            if (!event.accepted && event.key === Qt.Key_Escape) {
                popover.close()
                event.accepted = true
            }
        }

        MouseArea {
            x: entrance.x
            y: entrance.y
            width: entrance.width
            height: entrance.height
            acceptedButtons: Qt.AllButtons
        }

        Presence {
            id: entrance
            objectName: popover.name + ".presence"
            y: popover.hangs ? Tokens.barReach + Tokens.gap : 0
            lift: Tokens.lift
            origin: popover.corner
            fitsCard: true
            holdAt: Qt.point(popover.holdX, popover.floating ? 1 : 0)
            width: implicitWidth
            height: implicitHeight
            onImplicitWidthChanged: if (popover.shown && !popover.floating) popover.rehang()
        }
    }
}
