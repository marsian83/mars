pragma ComponentBehavior: Bound
pragma Singleton
import QtQuick

QtObject {
    function step(event: var): int {
        const ctrl = (event.modifiers & Qt.ControlModifier) !== 0
        const k = event.key
        if (k === Qt.Key_Down || k === Qt.Key_Tab || (ctrl && (k === Qt.Key_J || k === Qt.Key_N)))
            return 1
        if (k === Qt.Key_Up || k === Qt.Key_Backtab || (ctrl && (k === Qt.Key_K || k === Qt.Key_P)))
            return -1
        return 0
    }
    function activates(event: var): bool {
        const k = event.key
        return k === Qt.Key_Space || k === Qt.Key_Return || k === Qt.Key_Enter
    }
    function holds(outer: Item, item: Item): bool {
        for (let at = item; at; at = at.parent)
            if (at === outer)
                return true
        return false
    }
    function letGo(outer: Item): void {
        for (let at = outer.Window.activeFocusItem; holds(outer, at); at = at.parent)
            at.focus = false
    }
    function openerOf(item: Item): Item {
        for (let at = item; at; at = at.parent) {
            const menu = at as MenuOverlay
            if (menu)
                return menu.leaving ? openerOf(menu.opener) : item
        }
        return item
    }
    function scopeAround(item: Item): Item {
        let at = item?.parent ?? null
        while (at && !(at as FocusScope))
            at = at.parent
        return at
    }
    function giveBack(outer: Item, opener: Item): void {
        let hidden = null
        let showing = opener
        while (showing && !showing.visible) {
            hidden = showing
            showing = scopeAround(showing)
        }
        if (hidden?.focus)
            hidden.focus = false
        showing?.forceActiveFocus()
        if (holds(outer, outer.Window.activeFocusItem))
            letGo(outer)
    }
    function stopIn(outer: Item): Item {
        if (!outer.visible || !outer.enabled)
            return null
        const first = outer.activeFocusOnTab ? outer : outer.nextItemInFocusChain(true)
        return holds(outer, first) ? first : null
    }
    function leaveBack(scope: Item): void {
        scope.nextItemInFocusChain(false)?.forceActiveFocus(Qt.BacktabFocusReason)
    }
    function typedLetter(event: var): string {
        const printable = event.text.length === 1 && event.text > " " && event.text !== "\u007f"
        return printable && !(event.modifiers & (Qt.AltModifier | Qt.ControlModifier | Qt.MetaModifier)) ? event.text : ""
    }
    function asksMenu(event: var): bool {
        return event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier) !== 0)
    }
}
