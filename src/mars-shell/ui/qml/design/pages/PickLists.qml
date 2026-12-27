pragma ComponentBehavior: Bound
pragma Singleton
import QtQuick

QtObject {
    function isPick(child: Item): bool {
        if (child as Flow || child as Grid)
            return false
        const stop = child.visible ? ListKeys.stopIn(child) : null
        if (stop?.Accessible.role !== Accessible.RadioButton)
            return false
        const row = RowAround.rowOf(stop)
        return !row || !ListKeys.holds(child, row) || row.spokenRole === Accessible.RadioButton
    }
    function picksIn(list: Item): list<Item> {
        return Array.from(list.children).filter(child => isPick(child))
    }
    function listsAround(item: Item, page: Item): var {
        const lists = []
        for (let child = item; child && child !== page; child = child.parent) {
            const list = child.parent
            if (!(list as Column || list as Row || list as Flow || list as Grid) || !isPick(child))
                continue
            const picks = picksIn(list)
            if (picks.length > 1)
                lists.push({ list: list, pick: child, picks: picks })
        }
        return lists
    }
    function isPassed(left: var, item: Item): bool {
        return left.some(around => !ListKeys.holds(around.pick, item) && around.picks.some(pick => ListKeys.holds(pick, item)))
    }
    function pastPicks(from: Item, reached: Item, step: int, page: Item): Item {
        const left = listsAround(from, page)
        let at = reached
        while (isPassed(left, at)) {
            at = at.nextItemInFocusChain(step > 0)
            if (at === reached)
                return reached
        }
        if (!ListKeys.holds(page, at))
            return at
        const entered = listsAround(at, page).filter(around => !around.picks.some(pick => ListKeys.holds(pick, from))).pop()
        const chosen = entered?.picks.find(pick => ListKeys.stopIn(pick).Accessible.checked) ?? entered?.picks[0]
        return chosen ? ListKeys.stopIn(chosen) : at
    }
    function placed(around: var): var {
        return around.picks.map(pick => {
            const at = pick.mapToItem(around.list, 0, 0)
            return { stop: ListKeys.stopIn(pick), left: at.x, middle: at.x + pick.width / 2, top: at.y, bottom: at.y + pick.height }
        }).sort((one, other) => one.top - other.top || one.left - other.left)
    }
    function beside(spots: var, at: int, key: int): var {
        const here = spots[at]
        const isOnLine = spot => spot.top < here.bottom && spot.bottom > here.top
        const isNearer = (one, other) => Math.abs(one.middle - here.middle) - Math.abs(other.middle - here.middle)
        if (key === Qt.Key_Home)
            return spots[0]
        if (key === Qt.Key_End)
            return spots[spots.length - 1]
        if ((key === Qt.Key_Left || key === Qt.Key_Right) && spots.some(spot => spot !== here && isOnLine(spot)))
            return spots[at + (key === Qt.Key_Right ? 1 : -1)]
        const isDown = key === Qt.Key_Down
        if (!isDown && key !== Qt.Key_Up)
            return undefined
        const beyond = spots.filter(spot => isDown ? spot.top >= here.bottom : spot.bottom <= here.top)
        const line = isDown ? beyond[0] : beyond[beyond.length - 1]
        return beyond.filter(spot => spot.top < line.bottom && spot.bottom > line.top).sort(isNearer)[0]
    }
    function stopTowards(stop: Item, key: int, page: Item): Item {
        const around = listsAround(stop, page)[0]
        if (!around || ListKeys.stopIn(around.pick) !== stop)
            return null
        const spots = placed(around)
        return beside(spots, spots.findIndex(spot => spot.stop === stop), key)?.stop ?? null
    }
}
