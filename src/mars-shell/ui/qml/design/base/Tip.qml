pragma ComponentBehavior: Bound
pragma Singleton
import QtQuick

QtObject {
    id: tip

    readonly property int hoverMs: 500
    readonly property int browseMs: 60
    readonly property int browseOffMs: 500
    readonly property int roomAround: 4
    readonly property int pointerReach: 32
    readonly property int tallest: 56
    readonly property int cursorSize: 24
    readonly property int cursorTip: 4
    readonly property int padX: 9
    readonly property int padY: 5
    readonly property int widestChars: 50
    readonly property int mostLines: 8

    property Item owner: null
    property string text
    property string keys
    property point pointer: Qt.point(0, 0)
    property bool showing: false
    property bool browsing: false

    function hover(item: Item, text: string, keys: string, px: real, py: real): void {
        if (!text) {
            leave(item)
            return
        }
        const same = owner === item
        if (showing && same) {
            tip.text = text
            tip.keys = keys
            return
        }
        showing = false
        owner = item
        tip.text = text
        tip.keys = keys
        pointer = isNaN(px) || isNaN(py) ? Qt.point(item.width / 2, item.height / 2) : Qt.point(px, py)
        delay.interval = browsing ? browseMs : hoverMs
        delay.restart()
    }

    function leave(item: Item): void {
        if (item !== owner)
            return
        delay.stop()
        if (showing) {
            browsing = true
            browseOff.restart()
        }
        showing = false
        owner = null
    }

    property Timer delay: Timer {
        onTriggered: {
            if (tip.owner) {
                tip.showing = true
                tip.browsing = true
                tip.browseOff.stop()
            }
        }
    }
    property Timer browseOff: Timer {
        interval: tip.browseOffMs
        onTriggered: tip.browsing = false
    }

    readonly property rect around: {
        const o = owner
        if (!o)
            return Qt.rect(0, 0, 0, 0)
        const r = o.mapToItem(null, 0, 0, o.width, o.height)
        const x = Math.floor(r.x) - roomAround, y = Math.floor(r.y) - roomAround
        return Qt.rect(x, y, Math.ceil(r.width) + 2 * roomAround, Math.ceil(r.height) + 2 * roomAround)
    }
    readonly property point pointerInWindow: owner ? owner.mapToItem(null, pointer.x, pointer.y) : Qt.point(0, 0)
    readonly property rect anchor: around.height > tallest
                                   ? Qt.rect(Math.round(pointerInWindow.x) - cursorTip, Math.round(pointerInWindow.y) - cursorTip,
                                             cursorSize, cursorSize)
                                   : around
    readonly property int shift: {
        if (around.height > tallest)
            return 0
        const fromMiddle = Math.round(pointerInWindow.x) - (around.x + Math.floor(around.width / 2))
        return fromMiddle > pointerReach ? fromMiddle - pointerReach
             : fromMiddle < -pointerReach ? fromMiddle + pointerReach : 0
    }

    property TipWindow popup: TipWindow {
        owner: tip.owner
        anchorRect: tip.anchor
        shift: tip.shift
        shown: tip.showing && tip.text !== "" && ownerShown
        width: Math.ceil(box.width)
        height: Math.ceil(box.height)

        GlassFace {
            id: box
            width: Math.ceil(label.width + hint.width) + 2 * tip.padX + 2 * hairline
            height: label.implicitHeight + 2 * tip.padY + 2 * hairline
            radius: Tokens.pillCorner(Math.min(height, metrics.height + 2 * tip.padY + 2 * hairline))
            ground: 1

            Txt {
                id: label
                x: tip.padX + box.hairline
                y: tip.padY + box.hairline
                width: Math.min(implicitWidth, tip.widestChars * metrics.averageCharacterWidth)
                text: tip.text
                size: Tokens.secondary
                wrapMode: Text.Wrap
                maximumLineCount: tip.mostLines
                elide: Text.ElideRight
            }
            Txt {
                id: hint
                visible: tip.keys !== ""
                x: label.x + label.width
                y: label.y + label.implicitHeight - implicitHeight
                width: visible ? implicitWidth : 0
                leftPadding: Tokens.controlGap + Tokens.keycapGap
                text: tip.keys
                size: Tokens.secondary
                color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            }
            FontMetrics { id: metrics; font: label.font }
        }
    }
}
