pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: keys

    required property Overview overview
    required property int columns
    readonly property var steps: ({
        [Qt.Key_Left]: -1, [Qt.Key_H]: -1, [Qt.Key_Right]: 1, [Qt.Key_L]: 1,
        [Qt.Key_Tab]: 1, [Qt.Key_Backtab]: -1
    })
    readonly property var slides: ({ [Qt.Key_Left]: -1, [Qt.Key_H]: -1, [Qt.Key_Right]: 1, [Qt.Key_L]: 1 })
    readonly property var rows: ({ [Qt.Key_Up]: -1, [Qt.Key_K]: -1, [Qt.Key_Down]: 1, [Qt.Key_J]: 1 })
    readonly property var picks: [Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space]

    function from(nums: var): int {
        for (const candidate of [overview.selected, overview.hover, overview.model.active])
            if (nums.includes(candidate))
                return nums.indexOf(candidate)
        return 0
    }

    function step(key: int, at: int, count: int): int {
        if (key in rows)
            return at + rows[key] * columns
        const to = at + steps[key]
        return key === Qt.Key_Tab || key === Qt.Key_Backtab ? (to + count) % count : to
    }

    function pressed(event: KeyEvent): void {
        event.accepted = true
        if (event.key === Qt.Key_Escape) {
            overview.cancel(false)
            return
        }
        if (!overview.interactive)
            return
        const nums = overview.model.workspaces.map(w => w.num)
        const at = from(nums)
        if (event.modifiers & Qt.ShiftModifier && event.key in slides) {
            overview.scrollStrip(overview.model.active, slides[event.key])
            return
        }
        if (event.key in steps || event.key in rows) {
            const to = step(event.key, at, nums.length)
            if (to >= 0 && to < nums.length) {
                overview.selected = nums[to]
                overview.hover = -1
                overview.hoverWindow = ""
            }
            return
        }
        if (picks.includes(event.key)) {
            overview.choose(nums[at], "")
            return
        }
        const keyed = overview.model.workspaces.find(w => event.text !== "" && w.key === event.text)
        if (keyed)
            overview.choose(keyed.num, "")
        else if (event.text === "")
            event.accepted = false
    }
}
