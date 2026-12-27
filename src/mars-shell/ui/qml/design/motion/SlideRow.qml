pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: row

    property real spacing: 0
    readonly property var slots: Array.prototype.filter.call(children, child => child instanceof SlideItem)
    readonly property var staying: slots.filter(slot => slot.present)
    readonly property real drawnWidth: slots.length ? slots[slots.length - 1].trailing : 0

    implicitWidth: staying.reduce((sum, slot) => sum + slot.wide, 0) + spacing * Math.max(0, staying.length - 1)
    implicitHeight: staying.reduce((most, slot) => Math.max(most, slot.height * slot.wide / slot.natural), 0)

    Spring { id: gap; feel: Feels.fit; target: row.spacing }

    Component.onCompleted: {
        slots.forEach((slot, index) => {
            slot.spacing = Qt.binding(() => gap.value)
            if (index === 0)
                return
            const previous = slots[index - 1]
            slot.itemsBefore = Qt.binding(() => previous.itemsBefore + previous.share)
            slot.startsAt = Qt.binding(() => previous.trailing)
        })
    }
}
