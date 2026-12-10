pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: sheet

    property string name
    property bool isOpen: false
    property point origin: Qt.point(0.5, 0.5)
    property bool cache: true
    property bool systemModal: false
    property bool backdropCloses: !systemModal
    property int keyboard: LayerSurface.KeyboardExclusive
    property bool away: false
    property var awayTo: null
    property real openedHeight: 0
    default property alias card: cardPresence.content
    readonly property alias presence: cardPresence
    readonly property var window: sheetLayer.window
    readonly property var surfaces: [sheetLayer]
    readonly property real screenHeight: sheetLayer.height
    signal opening(var args)
    signal gone()
    signal keyPressed(var event)

    function toggle(a: var): void { isOpen ? close() : open(a) }
    function open(a: var): void {
        if (isOpen)
            return
        isOpen = true
        opening(a ?? [])
        Shell.setShown(name, true)
        if (!away)
            appear()
    }
    function appear(): void {
        frost.show(() => {
            if (!sheet.isOpen || sheet.away)
                return
            sheetLayer.shown = true
            sheet.openedHeight = cardPresence.implicitHeight
            cardPresence.enter()
            scope.forceActiveFocus()
            if (sheet.keyboard === LayerSurface.KeyboardOnDemand)
                sheetLayer.takeKeyboard()
        })
    }
    function stepAside(): void {
        frost.hide()
        if (!sheetLayer.shown)
            return
        if (awayTo !== null)
            cardPresence.setHome(awayTo.x, awayTo.y)
        cardPresence.leave(() => {
            if (sheet.away)
                sheetLayer.shown = false
        })
    }
    function close(): void {
        if (!isOpen)
            return
        isOpen = false
        Shell.setShown(name, false)
        frost.hide()
        cardPresence.settle()
        sheetLayer.shown = false
        gone()
    }

    onAwayChanged: {
        if (!isOpen)
            return
        if (away)
            stepAside()
        else
            appear()
    }

    Frost { id: frost }
    OtherScreens {
        active: sheet.systemModal && sheet.isOpen
        name: frost.name
        here: frost.screenName
        shown: frost.shown
        frosted: true
    }

    LayerSurface {
        id: sheetLayer
        name: sheet.name
        layer: LayerSurface.Overlay
        anchors: LayerSurface.AnchorTop | LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
        exclusiveZone: -1
        keyboard: sheet.keyboard

        MouseArea {
            width: sheetLayer.width
            height: sheetLayer.height
            acceptedButtons: Qt.AllButtons
            onPressed: if (sheet.backdropCloses) sheet.close()
        }

        FocusScope {
            id: scope
            width: sheetLayer.width
            height: sheetLayer.height
            focus: true
            Keys.onPressed: event => {
                sheet.keyPressed(event)
                if (!event.accepted && event.key === Qt.Key_Escape) {
                    sheet.close()
                    event.accepted = true
                }
            }
            Presence {
                id: cardPresence
                x: Math.round((parent.width - width) / 2)
                y: Math.max(0, Math.min(Math.round((parent.height - sheet.openedHeight) / 2), parent.height - height))
                width: implicitWidth
                height: implicitHeight
                origin: sheet.origin
                cache: sheet.cache
                fitsCard: true
                holdAt: Qt.point(0.5, 0)
                MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons; z: -1 }
            }
        }
    }
}
