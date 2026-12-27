pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: menu

    property var choices: []
    property string heading: ""
    property point at: Qt.point(0, 0)
    property bool open: false
    property bool leaving: false
    property Item held: null
    property Item _marked: null
    property var whenAnswered: null
    property Item returnTo: null
    property Item _returnScope: null
    property Page _page: null
    readonly property bool _pageGone: open && _page !== null && (!_page.visible || (_page.pages !== null && _page.pages.current !== _page.name))
    property Component overChoices: null
    property Component underChoices: null
    property bool upward: false
    readonly property int movables: choices.filter(choice => choice !== null && choice.indexOf("movable") >= 2).length
    readonly property Reorder arrangement: Reorder { onMoved: (from, to) => menu.moved(from, to) }
    signal closed()
    signal moved(int from, int to)

    readonly property real from: Tokens.reducedMotion ? 1 : 0.90
    readonly property real to: Tokens.reducedMotion ? 1 : 0.96
    readonly property real drop: Tokens.reducedMotion ? 0 : 4
    readonly property real minWidth: 170
    readonly property real screenMargin: 4
    readonly property real rowHeight: Tokens.menuRowHeight
    readonly property real lineHeight: 9
    readonly property real rowInset: 10
    readonly property real headingPadY: 4
    readonly property real glyphColumn: 26
    readonly property int pictureSize: 16
    readonly property real detailGap: 12
    readonly property real exampleMost: 180
    readonly property real headingMost: 360

    function keyed(label: string, keys: list<string>): var {
        return ["", label, "", "", keys]
    }
    function picks(options: var, chosen: var, picked: var): var {
        return options.map(option => option === null ? null
            : [option[2] || option[3] ? ["", option[0], option[2] ?? "", "", [], option[3] ?? null] : option[0], () => {
                if (option[1] !== chosen)
                    picked(option[1])
            }].concat(option[1] === chosen ? ["current"] : []))
    }
    function under(item: Item, list: var, head: string): void {
        popup(item, item.width / 2, item.height, list, head)
    }
    function confirm(item: Item, verb: string, heading: string, fn: var): void {
        confirmWithAnswer(item, verb, heading, confirmed => { if (confirmed) fn() })
    }
    function confirmWithAnswer(item: Item, verb: string, heading: string, answered: var): void {
        held = item && item.held !== undefined ? item : null
        popupWithAnswer(item, item.width / 2, item.height, [[verb, () => menu.settle(true), "danger"]], heading, answered)
    }
    function settle(confirmed: bool): void {
        const answered = whenAnswered
        whenAnswered = null
        if (answered)
            answered(confirmed)
    }
    function over(item: Item, list: var, head: string): void {
        upward = true
        popup(item, item.width / 2, 0, list, head)
    }
    function popup(item: Item, x: real, y: real, list: var, head: string): void {
        popupWithAnswer(item, x, y, list, head, null)
    }
    function popupWithAnswer(item: Item, x: real, y: real, list: var, head: string, answered: var): void {
        settle(false)
        whenAnswered = answered
        arrangement.clear()
        const root = item.Window.window ? item.Window.window.contentItem : null
        if (!root || ((!list || !list.length) && !overChoices && !underChoices)) {
            if (!open) held = null
            settle(false)
            return
        }
        const had = item.Window.window.activeFocusItem
        if (!open && had && !_inside(had))
            _returnsTo(ListKeys.openerOf(had))
        if (item !== overlay.parent)
            _page = _pageAround(item)
        overlay.parent = root
        const p = item.mapToItem(root, x, y)
        choices = list
        heading = head ?? ""
        column.toTop()
        column.focusIndex = -1
        at = p
        limit.stop()
        leaving = false
        open = true
        if (_marked && _marked !== held)
            _marked.held = false
        _marked = held
        if (held) held.held = true
        card.forceActiveFocus()
        scaling.jump(from)
        alpha.jump(0)
        scaling.feel = Feels.unfold
        scaling.target = 1
        alpha.target = 1
    }

    function rearranged(list: var): void {
        choices = list
        arrangement.commit()
    }

    function dismiss(): void {
        arrangement.clear()
        limit.stop()
        upward = false
        overChoices = null
        underChoices = null
        const hadKeys = card.activeFocus || catcher.activeFocus
        open = false
        leaving = false
        if (held) held.held = false
        if (_marked) _marked.held = false
        _marked = null
        held = null
        if (hadKeys)
            ListKeys.giveBack(overlay, returnTo ?? _returnScope)
        closed()
        settle(false)
    }

    onVisibleChanged: if (!visible && open) leave()
    on_PageGoneChanged: if (_pageGone) leave()

    function _said(choice: var): bool {
        return choice === null || choice.indexOf("heading") >= 2
    }
    function _checkable(choice: var): bool {
        return choice !== null && (choice.indexOf("checked") >= 2 || choice.indexOf("unchecked") >= 2)
    }
    function _flipped(choice: var): var {
        return choice.slice(0, 2).concat(choice.slice(2).map(style => style === "checked" ? "unchecked" : style === "unchecked" ? "checked" : style))
    }

    function _returnsTo(item: Item): void {
        returnTo = item
        _returnScope = ListKeys.scopeAround(item)
    }
    function _pageAround(item: Item): Page {
        let at = item
        while (at && !(at as Page))
            at = at.parent
        return at as Page
    }
    function _inside(item: Item): bool {
        for (let p = item; p; p = p.parent)
            if (p === overlay)
                return true
        return false
    }

    function leave(): void {
        if (leaving)
            return
        const hadKeys = card.activeFocus
        leaving = true
        scaling.feel = Feels.leave
        scaling.target = to
        alpha.target = 0
        limit.restart()
        if (hadKeys)
            catcher.forceActiveFocus()
    }

    function chooseAt(index: int): void {
        const choice = choices[index]
        if (!open || leaving || _said(choice) || choice.indexOf("disabled") >= 2)
            return
        const call = choice[1]
        if (_checkable(choice)) {
            choices = Array.from(choices).map((entry, at) => at === index ? _flipped(entry) : entry)
            call()
            return
        }
        if (typeof call === "object" && call !== null) {
            overChoices = null
            underChoices = null
            const inner = typeof call[1] === "function" ? call[1]() : call[1]
            popup(overlay.parent, at.x, at.y, inner && inner.length ? inner : [["Nothing here", null, "disabled"]], call[0])
            return
        }
        leave()
        if (typeof call === "function")
            call()
        const w = overlay.Window.window
        const now = w ? w.activeFocusItem : null
        if (now && !_inside(now))
            _returnsTo(now)
        if (open)
            catcher.forceActiveFocus()
    }

    component BetweenLine: Item {
        x: Tokens.menuPad
        width: column.width - 2 * Tokens.menuPad
        height: menu.lineHeight
        Rectangle {
            y: (menu.lineHeight - 1) / 2
            width: parent.width
            height: 1
            color: Theme.alpha(Theme.fg, Tokens.divider)
        }
    }

    MenuOverlay {
        id: overlay
        readonly property bool windowShown: Window.window?.visible ?? true
        opener: menu.returnTo
        leaving: menu.leaving
        onLeaveAsked: if (menu.open) menu.leave()
        visible: menu.open
        onWindowShownChanged: if (!windowShown && menu.open) menu.dismiss()
        z: 1000
        anchors.fill: parent

        Spring { id: scaling; feel: Feels.unfold; target: 1 }
        Spring {
            id: alpha
            feel: Feels.fade
            target: 1
            onValueChanged: if (menu.leaving && value < 0.02) menu.dismiss()
            onSettled: if (menu.leaving) menu.dismiss()
        }
        Timer { id: limit; interval: Feels.leaveLimitMs; onTriggered: menu.dismiss() }

        Item {
            id: catcher
            Keys.onPressed: event => {
                if (!menu.leaving)
                    return
                const target = menu.returnTo
                menu.dismiss()
                const k = event.key
                if (target && k !== Qt.Key_Return && k !== Qt.Key_Enter && k !== Qt.Key_Escape && k !== Qt.Key_Space)
                    Shell.forwardKey(target, event)
                event.accepted = true
            }
        }

        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            hoverEnabled: true
            onPressed: Qt.callLater(menu.dismiss)
        }

        FocusScope {
            id: card
            objectName: "menu.card"
            function step(d: int): void {
                if (menu.choices.length > 0) {
                    column.move(d)
                    return
                }
                const from = ListKeys.holds(card, card.Window.activeFocusItem) ? card.Window.activeFocusItem : card
                from.nextItemInFocusChain(d > 0)?.forceActiveFocus(d > 0 ? Qt.TabFocusReason : Qt.BacktabFocusReason)
            }
            readonly property real widestChoice: Array.from({ length: entries.count }, (_, i) => entries.itemAt(i)?.naturalWidth ?? 0)
                                                      .reduce((widest, choice) => Math.max(widest, choice), 0)
            readonly property real widestPart: Math.max(overPart.active ? overPart.implicitWidth : 0, menu.heading !== "" ? Math.min(headingText.implicitWidth, menu.headingMost) : 0,
                                                        underPart.active ? underPart.implicitWidth : 0)
            readonly property real w: Math.min(Math.max(menu.minWidth, widestPart, widestChoice) + 2 * Tokens.menuPad,
                                               overlay.width - 2 * margin)
            readonly property real h: column.implicitHeight + 2 * Tokens.menuPad
            readonly property real margin: menu.screenMargin
            readonly property real whole: column.contentHeight + 2 * Tokens.menuPad
            readonly property real roomBelow: overlay.height - menu.at.y - 2 * margin
            readonly property real roomAbove: menu.at.y - 2 * margin
            readonly property bool down: menu.upward ? roomAbove < whole && roomBelow > roomAbove
                                                     : roomBelow >= whole || roomBelow >= roomAbove
            x: Math.max(margin, Math.min(menu.at.x - w / 2, overlay.width - w - margin))
            y: down ? menu.at.y + margin : menu.at.y - margin - h
            width: w
            height: h
            opacity: Math.max(0, Math.min(1, alpha.value))
            enabled: !menu.leaving
            TabFence.active: true
            Concentric.radius: Tokens.menuCorner
            Concentric.defaultRadius: Tokens.defaultMenuCorner
            Accessible.role: Accessible.PopupMenu
            Accessible.name: menu.heading
            transform: [
                Scale {
                    origin.x: menu.at.x - card.x
                    origin.y: menu.at.y - card.y
                    xScale: scaling.value
                    yScale: scaling.value
                },
                Translate { y: (card.down ? -1 : 1) * menu.drop * (1 - Math.max(0, Math.min(1, alpha.value))) }
            ]
            Keys.onEscapePressed: menu.dismiss()
            Keys.onUpPressed: column.move(-1)
            Keys.onDownPressed: column.move(1)
            Keys.onReturnPressed: column.focusIndex >= 0 ? menu.chooseAt(column.focusIndex) : column.move(1)
            Keys.onSpacePressed: column.focusIndex >= 0 ? menu.chooseAt(column.focusIndex) : column.move(1)
            Keys.onTabPressed: step(1)
            Keys.onBacktabPressed: step(-1)
            Keys.onPressed: event => {
                if (event.key === Qt.Key_Home || event.key === Qt.Key_End) {
                    column.focusIndex = event.key === Qt.Key_Home ? -1 : menu.choices.length
                    column.move(event.key === Qt.Key_Home ? 1 : -1)
                    event.accepted = true
                }
            }

            MouseArea {
                anchors.fill: parent
                acceptedButtons: Qt.AllButtons
                hoverEnabled: true
            }
            Shadow {
                card: bg
                radius: card.Concentric.radius
                layers: Tokens.shadowMenu
                room: Tokens.shadowMenuRoom
            }
            GlassFace {
                id: bg
                anchors.fill: parent
                radius: card.Concentric.radius
                ground: 1
                edgeAlpha: Tokens.divider
            }
            ScrollBox {
                id: column
                x: Tokens.menuPad
                y: Tokens.menuPad
                width: card.width - 2 * Tokens.menuPad
                maxHeight: Math.max(menu.rowHeight, (card.down ? card.roomBelow : card.roomAbove) - 2 * Tokens.menuPad)
                property int focusIndex: -1
                function move(d: int): void {
                    let i = focusIndex < 0 && d < 0 ? menu.choices.length : focusIndex
                    for (let n = 0; n < menu.choices.length; ++n) {
                        i = (i + d + menu.choices.length) % menu.choices.length
                        if (!menu._said(menu.choices[i])) {
                            focusIndex = i
                            const shown = entries.itemAt(i)
                            intoView(shown.y, shown.y + shown.height, false)
                            return
                        }
                    }
                }
                Loader {
                    id: overPart
                    active: menu.overChoices !== null
                    visible: active
                    focus: active
                    sourceComponent: menu.overChoices
                }
                BetweenLine { visible: menu.overChoices !== null && menu.choices.length > 0 }
                Txt {
                    id: headingText
                    visible: menu.heading !== ""
                    leftPadding: menu.rowInset
                    rightPadding: menu.rowInset
                    topPadding: menu.headingPadY
                    bottomPadding: menu.headingPadY
                    text: menu.heading
                    width: Math.min(implicitWidth, column.width)
                    wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                    size: Tokens.secondary
                    font.weight: Font.DemiBold
                    color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
                }
                Repeater {
                    id: entries
                    model: menu.choices.length
                    delegate: MenuChoice {
                        owner: menu
                        focused: column.focusIndex === index
                        width: column.width
                    }
                }
                BetweenLine { visible: menu.underChoices !== null && (menu.choices.length > 0 || menu.overChoices !== null) }
                Loader {
                    id: underPart
                    active: menu.underChoices !== null
                    visible: active
                    sourceComponent: menu.underChoices
                }
            }
        }
    }
}
