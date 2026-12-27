pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: group

    property bool returnsToSelected: false
    signal moved(ListRow row)

    function rowsIn(item: Item): list<ListRow> {
        const found = []
        for (const child of item.children) {
            const row = child as ListRow
            if (!child.visible)
                continue
            if (row)
                found.push(row)
            else
                found.push(...rowsIn(child))
        }
        return found
    }
    function land(row: ListRow): void {
        if (!row)
            return
        row.forceActiveFocus()
        moved(row)
    }
    function enter(): void {
        const rows = rowsIn(group)
        land(rows.find(row => row.selected) ?? rows[0] ?? null)
    }
    function forgetRow(): void {
        for (const row of rowsIn(group))
            row.focus = false
    }
    function step(by: int): void {
        const rows = rowsIn(group)
        const at = rows.findIndex(row => ListKeys.holds(row, group.Window.activeFocusItem))
        land(rows[at < 0 ? 0 : Math.max(0, Math.min(rows.length - 1, at + by))] ?? null)
    }

    activeFocusOnTab: true
    Accessible.role: Accessible.List
    onActiveFocusChanged: {
        if (returnsToSelected && !activeFocus && group.Window.active)
            forgetRow()
        else if (activeFocus && group.Window.activeFocusItem === group)
            enter()
    }
    Keys.onPressed: event => {
        const by = event.key === Qt.Key_Up ? -1 : event.key === Qt.Key_Down ? 1 : 0
        if (by !== 0) {
            step(by)
            event.accepted = true
        } else if (event.key === Qt.Key_Home || event.key === Qt.Key_End) {
            const rows = rowsIn(group)
            land(event.key === Qt.Key_Home ? rows[0] ?? null : rows[rows.length - 1] ?? null)
            event.accepted = true
        } else if (event.key === Qt.Key_Backtab) {
            ListKeys.leaveBack(group)
            event.accepted = true
        }
    }
}
