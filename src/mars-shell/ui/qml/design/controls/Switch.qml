pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: sw

    property bool checked: false
    property var act: null
    property var asks: null
    signal toggled(bool on)

    implicitWidth: 2 * (Tokens.switchKnob + 2 * knobInset)
    implicitHeight: Tokens.switchKnob + 2 * knobInset
    activeFocusOnTab: true
    Accessible.role: Accessible.CheckBox
    Accessible.name: RowAround.titleOf(sw)
    Accessible.checkable: true
    Accessible.checked: sw.shownOn
    Accessible.onToggleAction: sw.flip(!sw.shownOn)
    Accessible.onPressAction: sw.flip(!sw.shownOn)
    Keys.onPressed: event => {
        if (!RowAround.activates(sw, event))
            return
        event.accepted = true
        sw.flip(!sw.shownOn)
    }
    opacity: enabled ? 1 : 0.5
    layer.enabled: !enabled
    PixelSnap.active: layer.enabled

    readonly property real knobInset: 2
    readonly property real dragFromPx: 4
    readonly property real travel: width - Tokens.switchKnob - 2 * knobInset
    readonly property real pos: slide.value
    readonly property real squish: press.value * Tokens.switchSquish
    property bool dragging: false
    readonly property bool lit: slide.target >= 0.5
    readonly property bool shownOn: hold.shown === true
    onShownOnChanged: snapBack()
    Component.onCompleted: slide.jump(shownOn ? 1 : 0)

    function snapBack(): void {
        if (!dragging)
            slide.target = shownOn ? 1 : 0
    }
    function flip(on: bool): void {
        slide.target = on ? 1 : 0
        if (on === shownOn)
            return
        if (asks) {
            hold.choose(on, (asked, done) => sw.ask(asked, done))
            return
        }
        toggled(on)
        hold.choose(on, act)
    }
    function ask(on: bool, done: var): void {
        asks(on, confirmed => sw.answered(on, confirmed, done))
    }
    function answered(on: bool, confirmed: bool, done: var): void {
        if (!confirmed) {
            done(false, null)
            return
        }
        toggled(on)
        act(on, done)
    }

    HeldPick { id: hold; inEffect: sw.checked }
    Spring { id: slide; feel: Feels.snap }
    Spring { id: press; feel: Feels.press }

    RoundedBox {
        id: track
        anchors.fill: parent
        radius: height / 2
        color: sw.lit ? Theme.accent : Theme.alpha(Theme.fg, Tokens.switchOffAlpha)
        Behavior on color { ColorAnimation { duration: Tokens.switchColorMs; easing.type: Easing.OutQuad } }
    }

    FocusRing {
        visible: sw.activeFocus
        around: track
        cornerRadius: track.radius
    }

    Item {
        id: knob
        x: sw.knobInset + sw.pos * (sw.travel - sw.squish)
        y: sw.knobInset
        width: Tokens.switchKnob + sw.squish
        height: width
        Shadow {
            card: knob
            radius: height / 2
            layers: [[1, 2, 0.35], [0, 0, 0]]
            room: [3, 2, 4]
        }
        RoundedBox {
            anchors.fill: parent
            radius: height / 2
            color: "white"
        }
    }

    MouseArea {
        anchors.fill: parent
        preventStealing: true
        cursorShape: Qt.PointingHandCursor
        property real startX: 0
        property real startPos: 0
        property bool moved: false
        onPressedChanged: press.target = pressed ? 1 : 0
        onPressed: mouse => {
            startX = mouse.x
            startPos = sw.pos
            moved = false
        }
        onPositionChanged: mouse => {
            if (!moved && Math.abs(mouse.x - startX) < sw.dragFromPx)
                return
            moved = true
            sw.dragging = true
            slide.jump(Math.max(0, Math.min(1, startPos + (mouse.x - startX) / sw.travel)))
        }
        onReleased: {
            if (moved) {
                sw.dragging = false
                sw.flip(sw.pos >= 0.5)
            } else {
                sw.flip(!sw.lit)
            }
        }
        onCanceled: {
            sw.dragging = false
            sw.snapBack()
        }
    }
}
