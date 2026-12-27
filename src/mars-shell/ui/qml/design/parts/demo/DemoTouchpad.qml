pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: pad

    required property int fingers
    required property point at
    required property real spread
    required property bool touching

    readonly property real dot: 16
    readonly property real halo: 26
    readonly property real dotPitch: 21
    readonly property real tailAlpha: 0.22
    readonly property real dotAlpha: 0.7
    readonly property real landFrom: 0.6
    property point from: at

    implicitWidth: 176
    implicitHeight: 112
    Concentric.minimum: Tokens.control
    color: Theme.alpha(Theme.fg, Tokens.hover)
    border.width: 1
    border.color: Theme.alpha(Theme.fg, Tokens.divider)

    onTouchingChanged: {
        if (!touching)
            return
        from = at
        Qt.callLater(() => {
            cx.jump(pad.at.x)
            cy.jump(pad.at.y)
            gap.jump(pad.spread)
            pad.from = pad.at
        })
    }

    Spring { id: cx; feel: Feels.page; target: pad.at.x }
    Spring { id: cy; feel: Feels.page; target: pad.at.y }
    Spring { id: gap; feel: Feels.page; target: pad.spread }
    Spring { id: contact; feel: Feels.pop; target: pad.touching ? 1 : 0 }
    Spring { id: shown; feel: Feels.fade; target: pad.touching ? 1 : 0 }

    Repeater {
        model: pad.fingers
        Item {
            id: finger
            required property int index
            readonly property real offset: index - (pad.fingers - 1) / 2
            readonly property bool pinching: pad.fingers === 2 && pad.spread > 0
            readonly property real dx: pinching ? offset * 2 * gap.value * pad.width : offset * pad.dotPitch
            readonly property real dy: pinching ? -offset * 2 * gap.value * pad.height : 0
            readonly property real fromX: pad.from.x * pad.width + dx
            readonly property real fromY: pad.from.y * pad.height + dy
            readonly property real nowX: cx.value * pad.width + dx
            readonly property real nowY: cy.value * pad.height + dy
            opacity: Math.max(0, shown.value)

            RoundedBox {
                id: tail
                visible: !finger.pinching
                readonly property bool across: Math.abs(finger.nowX - finger.fromX) >= Math.abs(finger.nowY - finger.fromY)
                x: across ? Math.min(finger.fromX, finger.nowX) : finger.nowX - pad.dot / 2
                y: across ? finger.nowY - pad.dot / 2 : Math.min(finger.fromY, finger.nowY)
                width: across ? Math.abs(finger.nowX - finger.fromX) : pad.dot
                height: across ? pad.dot : Math.abs(finger.nowY - finger.fromY)
                radius: pad.dot / 2
                gradient: Gradient {
                    orientation: tail.across ? Gradient.Horizontal : Gradient.Vertical
                    GradientStop { position: 0; color: Theme.alpha(Theme.fg, finger.nowX >= finger.fromX && finger.nowY >= finger.fromY ? 0 : pad.tailAlpha) }
                    GradientStop { position: 1; color: Theme.alpha(Theme.fg, finger.nowX >= finger.fromX && finger.nowY >= finger.fromY ? pad.tailAlpha : 0) }
                }
            }
            RoundedBox {
                x: finger.nowX - width / 2
                y: finger.nowY - height / 2
                width: pad.halo
                height: pad.halo
                radius: width / 2
                color: Theme.alpha(Theme.fg, Tokens.fill)
                scale: pad.landFrom + (1 - pad.landFrom) * contact.value
            }
            RoundedBox {
                x: finger.nowX - width / 2
                y: finger.nowY - height / 2
                width: pad.dot
                height: pad.dot
                radius: width / 2
                color: Theme.alpha(Theme.fg, pad.dotAlpha)
                scale: pad.landFrom + (1 - pad.landFrom) * contact.value
            }
        }
    }
}
