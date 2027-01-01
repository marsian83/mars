pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: chargeLimit

    required property Power panel

    readonly property int debounceMs: 300
    readonly property var limitState: limit.data
    property int dragLimit: -1
    readonly property int shownLimit: dragLimit >= 0 ? dragLimit : (limitState.limit ?? 100)
    readonly property bool once: dragLimit < 0 && !!limitState.once

    function reset(): void {
        if (commit.running)
            return
        dragLimit = -1
        slider.value = Qt.binding(() => chargeLimit.shownLimit)
    }

    width: parent.width
    visible: !!limitState.supported

    Topic { id: limit; name: "power.limit" }

    Timer {
        id: commit
        interval: chargeLimit.debounceMs
        onTriggered: Core.call("power.limit", { value: chargeLimit.dragLimit }, (ok, r) => {
            chargeLimit.panel.reply("limit")(ok, r)
            chargeLimit.reset()
        })
    }

    Divider { section: true }
    Header {
        first: true
        inset: 0
        text: "Charge Limit"
        trail: Component { Txt { num: true; text: `${chargeLimit.shownLimit}%` } }
    }
    Slider {
        id: slider
        objectName: "power.limit"
        Accessible.name: "Charge Limit"
        width: parent.width
        from: chargeLimit.limitState.min ?? 50
        to: 100
        step: chargeLimit.limitState.step ?? 5
        value: chargeLimit.shownLimit
        marks: [50, 60, 70, 80, 90, 100].map(v => [v, `${v}`])
        onMoved: v => {
            const s = chargeLimit.limitState.step ?? 5
            chargeLimit.dragLimit = Math.max(chargeLimit.limitState.min ?? 50, Math.min(100, Math.round(v / s) * s))
            commit.restart()
        }
    }
    Item {
        width: parent.width
        height: Math.max(hint.implicitHeight, onceButton.implicitHeight) + Tokens.powerHintGap
        Txt {
            id: hint
            y: Tokens.powerHintGap + (parent.height - Tokens.powerHintGap - implicitHeight) / 2
            width: parent.width - (onceButton.visible ? onceButton.width + Tokens.powerRowGap : 0)
            role: "meta"
            wrapMode: Text.Wrap
            text: chargeLimit.dragLimit < 0 ? (chargeLimit.limitState.hint ?? "")
                : chargeLimit.dragLimit >= 100 ? "Charges to full" : `Holds at ${chargeLimit.dragLimit}% while plugged in`
        }
        PillButton {
            id: onceButton
            objectName: "power.once"
            x: parent.width - width
            y: Tokens.powerHintGap + (parent.height - Tokens.powerHintGap - height) / 2
            visible: chargeLimit.once || chargeLimit.shownLimit < 100
            text: "100% once"
            active: chargeLimit.once
            tip: "Charge to full this time; the limit comes back when you unplug"
            onClicked: Core.call("power.full_once", { on: !chargeLimit.limitState.once }, chargeLimit.panel.reply("once"))
        }
    }
}
