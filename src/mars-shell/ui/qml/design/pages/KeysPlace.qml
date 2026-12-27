pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: place

    property Item stop: null
    property Item unit: null
    property var levels: []
    property string title
    property bool noted: false
    signal stopGone()

    readonly property Connections watch: Connections {
        target: place.stop
        function onVisibleChanged(): void { if (!place.stop.visible) place.stopGone() }
    }
    onStopChanged: if (stop === null && noted) stopGone()

    function clear(): void {
        noted = false
        stop = null
        unit = null
        levels = []
        title = ""
    }
    function note(focused: Item, within: Item): void {
        clear()
        stop = focused
        title = RowAround.titleOf(focused)
        noted = true
        unit = RowAround.rowOf(focused)?.groupItem ?? focused
        const around = []
        for (let each = unit; each && each !== within; each = each.parent)
            around.push(beside(each))
        levels = around
    }
    function beside(each: Item): var {
        const units = unitsIn(each.parent)
        const at = units.indexOf(each)
        const next = units.slice(at + 1).find(other => ListKeys.stopIn(other) !== null) ?? null
        const before = units.slice(0, Math.max(0, at)).reverse().find(other => ListKeys.stopIn(other) !== null) ?? null
        return { list: each.parent, next: next, before: before, at: Math.max(0, at) }
    }
    function isGone(within: Item): bool {
        return noted && !(ListKeys.holds(within, stop) && stop.visible)
    }
    function land(within: Item): bool {
        const usable = ListKeys.holds(within, stop) && stop.visible && stop.enabled
        const landing = usable ? stop : landingBeside(within)
        landing?.forceActiveFocus(Qt.TabFocusReason)
        return landing !== null
    }
    function landingBeside(within: Item): Item {
        if (ListKeys.holds(within, unit) && unit.visible)
            return ListKeys.stopIn(unit) ?? unit
        for (const level of levels) {
            const near = nearIn(level, within)
            if (near)
                return ListKeys.stopIn(near)
        }
        return null
    }
    function nearIn(level: var, within: Item): Item {
        const units = ListKeys.holds(within, level.list) ? laidOut(level.list) : []
        const again = title === "" ? null : units.find(other => RowAround.titleOf(ListKeys.stopIn(other)) === title) ?? null
        return [again, level.next, level.before].find(other => ListKeys.holds(within, other) && ListKeys.stopIn(other) !== null)
            ?? units.slice(level.at).find(other => ListKeys.stopIn(other) !== null)
            ?? units.reverse().find(other => ListKeys.stopIn(other) !== null)
            ?? null
    }
    function laidOut(rows: var): list<Item> {
        rows.forceLayout?.()
        return unitsIn(rows)
    }
    function unitsIn(outer: Item): list<Item> {
        return Array.from(outer.children).filter(child => child.visible && child.height > 0).sort((one, other) => one.y - other.y || one.x - other.x)
    }
}
