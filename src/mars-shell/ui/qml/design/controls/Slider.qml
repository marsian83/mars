pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: slider

    property real from: 0
    property real to: 1
    property real value: 0
    property real step: 0.02
    property real pageStep: step
    property var marks: []
    readonly property bool dragging: drag.pressed
    property real held: 0
    readonly property real shown: dragging ? held : value
    signal moved(real value)
    signal released()

    readonly property real fraction: to > from ? Math.max(0, Math.min(1, (shown - from) / (to - from))) : 0
    property real padTop: 6
    property real padLeft: 2
    property real padRight: 2
    property real knobInset: 0
    readonly property real troughX: padLeft
    readonly property real troughWidth: width - padLeft - padRight
    readonly property int troughDrop: 3
    readonly property int knobBelowTrough: 4
    readonly property int tickGap: 6
    readonly property int tickHeight: 4
    readonly property real disabledOpacity: 0.5
    readonly property int wheelNotch: 120
    readonly property real troughY: padTop + troughDrop
    readonly property real travelX: troughX + knobInset
    readonly property real travelWidth: troughWidth - 2 * knobInset
    readonly property real knobX: travelX + fraction * travelWidth

    implicitWidth: 200
    implicitHeight: troughY + knobBelowTrough + (marks.length ? tickGap + tickHeight + markLabel.implicitHeight : 0)
    opacity: enabled ? 1 : disabledOpacity
    layer.enabled: !enabled
    PixelSnap.active: layer.enabled
    activeFocusOnTab: true
    Accessible.role: Accessible.Slider
    Accessible.name: RowAround.titleOf(slider)
    Accessible.onIncreaseAction: slider.moveOnce(slider.value + slider.step)
    Accessible.onDecreaseAction: slider.moveOnce(slider.value - slider.step)

    function moveOnce(wanted: real): void {
        held = value
        moveByHand(wanted)
        released()
    }
    function moveByHand(v: real): void {
        const clamped = Math.max(from, Math.min(to, v))
        const was = shown
        held = clamped
        if (clamped !== was)
            moved(clamped)
    }
    function valueForKey(key: int): real {
        switch (key) {
        case Qt.Key_Left:
        case Qt.Key_Down:
            return value - step
        case Qt.Key_Right:
        case Qt.Key_Up:
            return value + step
        case Qt.Key_PageDown:
            return value - pageStep
        case Qt.Key_PageUp:
            return value + pageStep
        case Qt.Key_Home:
            return from
        case Qt.Key_End:
            return to
        }
        return NaN
    }
    function insideScroller(): bool {
        for (let item = parent; item; item = item.parent) {
            const flick = item as Flickable
            if (flick && flick.interactive)
                return true
        }
        return false
    }
    function valueAt(x: real): real {
        return from + Math.max(0, Math.min(1, (x - travelX) / travelWidth)) * (to - from)
    }

    RoundedBox {
        x: slider.troughX
        y: slider.troughY
        width: slider.troughWidth
        height: Tokens.sliderTrack
        radius: height / 2
        color: Theme.alpha(Theme.fg, Tokens.trackAlpha)
    }
    RoundedBox {
        x: slider.troughX
        y: slider.troughY
        width: Math.max(height, slider.knobX - slider.troughX)
        height: Tokens.sliderTrack
        radius: height / 2
        color: Theme.fg
    }
    Keys.onPressed: event => {
        const wanted = slider.valueForKey(event.key)
        if (isNaN(wanted))
            return
        event.accepted = true
        slider.moveOnce(wanted)
    }

    RoundedBox {
        id: knob
        x: slider.knobX - width / 2
        y: slider.troughY + Tokens.sliderTrack / 2 - height / 2
        width: Tokens.sliderKnob
        height: width
        radius: width / 2
        color: Theme.fg
    }

    FocusRing {
        visible: slider.activeFocus
        around: knob
        cornerRadius: knob.radius
    }

    Repeater {
        model: slider.marks.length
        delegate: Item {
            id: mark
            required property int index
            readonly property var markData: slider.marks[index]
            readonly property real at: slider.travelX + (slider.to > slider.from ? (markData[0] - slider.from) / (slider.to - slider.from) : 0) * slider.travelWidth
            Rectangle {
                x: Math.round(mark.at - 0.5)
                y: slider.troughY + Tokens.sliderTrack + slider.tickGap
                width: 1
                height: slider.tickHeight
                color: Theme.alpha(Theme.fg, Tokens.indicatorAlpha)
            }
            Txt {
                x: Math.max(0, Math.min(slider.width - implicitWidth, mark.at - implicitWidth / 2))
                y: slider.troughY + Tokens.sliderTrack + slider.tickGap + slider.tickHeight
                text: mark.markData[1] ?? ""
                num: true
                size: Tokens.caption
                color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            }
        }
    }
    Txt { id: markLabel; visible: false; text: "0"; size: Tokens.caption }

    MouseArea {
        id: drag
        x: 0
        y: slider.troughY + Tokens.sliderTrack / 2 - Tokens.sliderKnob / 2
        width: slider.width
        height: Tokens.sliderKnob
        preventStealing: true
        property real grab: 0
        onPressed: mouse => {
            slider.held = slider.value
            const onKnob = Math.abs(mouse.x - slider.knobX) <= Tokens.sliderKnob / 2
            grab = onKnob ? mouse.x - slider.knobX : 0
            if (!onKnob)
                slider.moveByHand(slider.valueAt(mouse.x))
        }
        onPositionChanged: mouse => slider.moveByHand(slider.valueAt(mouse.x - grab))
        onReleased: slider.released()
        onWheel: wheel => {
            if (slider.insideScroller()) {
                wheel.accepted = false
                return
            }
            const notches = (wheel.angleDelta.y !== 0 ? wheel.angleDelta.y : -wheel.angleDelta.x) / slider.wheelNotch
            slider.moveByHand(slider.value + notches * slider.step)
        }
    }
}
