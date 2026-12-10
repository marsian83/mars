pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property real position
    property real from: 0
    property real to: 1
    property real step: 0.01
    property real pageStep: step
    property bool focusable: false
    property var marks: []
    property var act: null
    property var settle: null
    property var preview: null
    readonly property string mode: act !== null ? "live" : settle !== null ? "settle" : "still"
    readonly property RowSlider slider: belowItem as RowSlider
    readonly property bool dragging: slider !== null && slider.dragging
    readonly property real heldPosition: rest.waiting ? rest.asked : hold.holding ? hold.held : position
    readonly property real shownPosition: slider !== null ? slider.shown : heldPosition
    readonly property real snappedValue: snapped(shownPosition)
    signal slid(real position)

    function snapped(at: real): real {
        return from + Math.round((at - from) / step) * step
    }
    function ask(at: real): void {
        const value = snapped(at)
        if (mode === "live")
            hold.choose(value, (asked, done) => live.ask(asked, done))
        else if (mode === "settle")
            rest.move(value)
    }
    function settleAt(value: real, afterPreview: bool): void {
        if (!hold.choose(value, settle) && afterPreview)
            preview(value)
    }

    size: "short"
    valueNum: true
    HeldPick { id: hold; inEffect: row.snapped(row.position) }
    NewestCall { id: live; act: row.act }
    SliderRest {
        id: rest
        dragging: row.dragging
        preview: row.preview
        onSettled: (value, afterPreview) => row.settleAt(value, afterPreview)
    }
    below: Component {
        RowSlider {
            id: rowSlider
            from: row.from
            to: row.to
            step: row.step
            pageStep: row.pageStep
            activeFocusOnTab: row.focusable
            marks: row.marks
            onMoved: at => {
                row.ask(at)
                row.slid(at)
            }
            onReleased: rest.letGo()
            Binding on value { value: row.heldPosition; when: !rowSlider.dragging }
        }
    }
}
