pragma ComponentBehavior: Bound
pragma Singleton
import QtQuick

QtObject {
    function rowOf(item: Item): SettingsRow {
        for (let at = item?.parent ?? null; at; at = at.parent) {
            const row = at as SettingsRow
            if (row)
                return row
        }
        return null
    }
    function titleOf(item: Item): string {
        return rowOf(item)?.title ?? ""
    }
    function takesEnter(item: Item): bool {
        for (let at = item.parent; at; at = at.parent) {
            if (at as Group || at as WindowDialog)
                return (at as Group)?.roomy === true
            if (at as SettingsPage)
                return true
        }
        return false
    }
    function activates(item: Item, event: var): bool {
        return event.key === Qt.Key_Space || (ListKeys.activates(event) && takesEnter(item))
    }
}
