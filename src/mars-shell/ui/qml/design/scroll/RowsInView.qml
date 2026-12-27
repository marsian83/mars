pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: view

    required property ScrollBox box
    required property int count
    required property real rowHeight
    required property Component delegate
    property real corner: 0
    property string spoken
    property int cursor: 0
    readonly property int seam: 1
    readonly property int spare: 3
    readonly property int wanted: Math.min(count, Math.ceil(box.height / rowHeight) + 1 + 2 * spare)
    readonly property real startsAt: box.topOf(view)
    readonly property int first: Math.max(0, Math.min(count - slots.count, Math.floor((box.viewTop - startsAt) / rowHeight) - spare))
    signal activated(int index)
    signal leftAtTop()

    function indexIn(slot: int): int {
        const made = slots.count
        const index = first + ((slot - first) % made + made) % made
        return index < count ? index : -1
    }
    function topAt(index: int): real {
        return index * rowHeight - (index > 0 ? seam : 0)
    }
    function makeSlots(): void {
        while (slots.count < wanted)
            slots.append({ slot: slots.count })
    }
    function moveTo(index: int): void {
        cursor = Math.max(0, Math.min(count - 1, index))
        box.intoView(startsAt + topAt(cursor) - box.coveredAbove, startsAt + topAt(cursor + 1) + box.coveredBelow, false)
    }
    function stepOf(key: int): int {
        const page = Math.max(1, Math.floor(box.height / rowHeight) - 1)
        switch (key) {
        case Qt.Key_Down: return 1
        case Qt.Key_Up: return -1
        case Qt.Key_PageDown: return page
        case Qt.Key_PageUp: return -page
        case Qt.Key_Home: return -count
        case Qt.Key_End: return count
        }
        return 0
    }

    implicitHeight: count > 0 ? count * rowHeight - seam : 0
    width: parent ? parent.width : implicitWidth
    onWantedChanged: makeSlots()
    onCountChanged: cursor = Math.max(0, Math.min(cursor, count - 1))
    Component.onCompleted: makeSlots()
    activeFocusOnTab: count > 0
    onActiveFocusChanged: if (activeFocus && box.followsFocus) moveTo(cursor)
    Accessible.role: Accessible.Button
    Accessible.name: spoken
    Accessible.onPressAction: view.activated(view.cursor)
    Keys.onPressed: event => {
        const step = view.stepOf(event.key)
        if (ListKeys.activates(event))
            view.activated(view.cursor)
        else if (event.key === Qt.Key_Up && view.cursor === 0)
            view.leftAtTop()
        else if (step !== 0)
            view.moveTo(view.cursor + step)
        else
            return
        event.accepted = true
    }

    ListModel { id: slots }
    Repeater {
        model: slots
        delegate: view.delegate
    }
    Item {
        id: place
        y: view.topAt(view.cursor) + (view.cursor > 0 ? view.seam : 0)
        width: view.width
        height: view.rowHeight - view.seam
    }
    FocusRing {
        visible: view.activeFocus
        around: place
        cornerRadius: view.cursor === 0 || view.cursor === view.count - 1 ? view.corner : 0
        z: 1
    }
}
