pragma ComponentBehavior: Bound
import QtQuick

KeyDriven {
    id: keys

    required property Pages stack
    readonly property Component leftPlace: KeysPlace {}
    property var leftPlaces: ({})
    readonly property KeysPlace place: KeysPlace { onStopGone: Qt.callLater(keys.regain) }
    readonly property Connections steps: Connections {
        target: keys.stack
        function onCurrentChanged(): void { keys.carry(keys.stack.leavingPage, keys.stack.currentPage) }
    }
    readonly property Connections moves: Connections {
        target: keys.window
        enabled: keys.on
        function onActiveFocusItemChanged(): void { keys.follow() }
    }

    function focused(): Item {
        return window?.activeFocusItem ?? null
    }
    function leftOn(page: Page): KeysPlace {
        leftPlaces[page.name] = leftPlaces[page.name] ?? leftPlace.createObject(keys)
        return leftPlaces[page.name]
    }
    function carry(from: Page, to: Page): void {
        if (!from)
            return
        const carried = on && ListKeys.holds(from, focused())
        const back = from.backTo === to.name
        if (!back && carried)
            leftOn(from).note(focused(), from)
        else if (!back)
            leftPlaces[from.name]?.clear()
        if (carried)
            Qt.callLater(keys.land, to, back)
    }
    function land(shown: Page, back: bool): void {
        const left = leftPlaces[shown.name] ?? null
        if (back && !left?.noted) {
            shown.forceActiveFocus()
            return
        }
        if (back && left.land(shown))
            return
        const next = shown.nextItemInFocusChain(true)
        if (ListKeys.holds(shown, next))
            next.forceActiveFocus(Qt.TabFocusReason)
    }
    function landAt(item: Item, shown: Page): void {
        const next = ListKeys.stopIn(item) ?? item.nextItemInFocusChain(true)
        if (ListKeys.holds(shown, next))
            moveTo(PickLists.pastPicks(item, next, 1, shown), 1)
        else
            land(shown, false)
    }
    function landIfNowhere(): void {
        if (areNowhere(stack.currentPage))
            land(stack.currentPage, false)
    }
    function areNowhere(shown: Page): bool {
        const item = focused()
        const isOnlyScope = item as FocusScope !== null || item as Loader !== null
        return !item || isOnlyScope && ListKeys.holds(shown, item) || ListKeys.holds(item, shown)
    }
    function moveTo(stop: Item, step: int): void {
        if (stop !== focused())
            stop.forceActiveFocus(step < 0 ? Qt.BacktabFocusReason : Qt.TabFocusReason)
    }
    function goOn(step: int): bool {
        const shown = stack.currentPage
        const from = place.noted && areNowhere(shown) ? place.stop ?? place.unit ?? focused() : focused()
        const next = from.nextItemInFocusChain(step > 0)
        if (next)
            moveTo(next, step)
        return next !== null
    }
    function steer(key: int): bool {
        const stop = PickLists.stopTowards(focused(), key, stack.currentPage)
        stop?.forceActiveFocus(Qt.TabFocusReason)
        return stop !== null
    }
    function follow(): void {
        const shown = stack.currentPage
        if (!on || !shown)
            return
        if (areNowhere(shown))
            Qt.callLater(keys.regain)
        else if (focused() !== place.unit && ListKeys.holds(shown, focused()))
            place.note(focused(), shown)
    }
    function regain(): void {
        const shown = stack.currentPage
        if (on && shown && place.isGone(shown) && (areNowhere(shown) || !focused().visible))
            place.land(shown)
    }

    onTabbed: (from, step) => {
        const shown = stack.currentPage
        if (ListKeys.holds(shown, focused()))
            moveTo(PickLists.pastPicks(from, focused(), step, shown), step)
    }
    onOnChanged: on ? follow() : place.clear()
}
