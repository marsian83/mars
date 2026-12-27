pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: reveal

    required property SettingsPage page
    required property PageKeys keys
    required property Pages stack
    required property Column mainColumn
    required property ScrollBox mainScroller
    required property Item aside
    property string title
    property Column column: mainColumn
    property ScrollBox scroller: mainScroller
    property Item following: null
    property bool unfoldedOne: false
    property bool keysOwed: false
    readonly property bool running: waiting.running

    function start(rowTitle: string): void {
        const owed = keysOwed
        stop()
        keysOwed = owed
        if (rowTitle === "") {
            payKeys(null)
            return
        }
        showHolderOf(rowTitle)
        title = rowTitle
        waiting.interval = page.revealWaitMs
        waiting.start()
        look()
    }
    function showHolderOf(rowTitle: string): void {
        const subpage = page.subpageWith(rowTitle)
        if (subpage === null) {
            stack.home()
            return
        }
        column = subpage.column
        scroller = subpage.scroller
        stack.enter(subpage.name)
    }
    function stop(): void {
        waiting.stop()
        title = ""
        unfoldedOne = false
        keysOwed = false
        following = null
        column = mainColumn
        scroller = mainScroller
    }
    function giveWay(): void {
        if (keysOwed)
            Qt.callLater(keys.landIfNowhere)
        stop()
    }
    function leave(): void {
        stop()
        flasher.hide()
    }
    function landKeys(): void {
        if (following !== null) {
            keys.landAt(following, stack.currentPage)
            return
        }
        keysOwed = true
        stack.currentPage.forceActiveFocus()
    }
    function payKeys(item: Item): void {
        if (!keysOwed)
            return
        keysOwed = false
        if (!keys.areNowhere(stack.currentPage))
            return
        if (item)
            keys.landAt(item, stack.currentPage)
        else
            keys.land(stack.currentPage, false)
    }
    function look(): void {
        if (!page.visible)
            return
        const found = shownTitled(column, title) ?? unfolded(column, title)
        if (found === null) {
            flashInPlace(shownTitled(aside, title))
            return
        }
        following = found
        scroller.reveal(found, true)
        flashOver(found)
        payKeys(found)
        waiting.interval = Tokens.revealSteadyMs
        waiting.restart()
    }
    function flashInPlace(item: Item): void {
        if (item === null)
            return
        flashOver(item)
        payKeys(null)
        stop()
    }
    function follow(): void {
        if (!following.visible) {
            stop()
            return
        }
        scroller.reveal(following, true)
        waiting.restart()
    }
    function timedOut(): void {
        if (following === null) {
            const near = nearestShown(title)
            if (near !== null)
                scroller.reveal(near, true)
            else
                scroller.toTop()
            payKeys(near)
        }
        stop()
    }
    function flashOver(item: Item): void {
        flasher.parent = (item as SettingsRow)?.flashArea ?? (item as Header)?.flashArea
        flasher.play()
    }
    function isTitled(item: Item, rowTitle: string): bool {
        return (item as SettingsRow)?.foundAs === rowTitle || (item as Header)?.text === rowTitle
    }
    function nearestShown(rowTitle: string): Item {
        const hidden = itemTitled(column, rowTitle)
        for (let at = hidden?.parent ?? null; at !== null && at !== column; at = at.parent) {
            if (at.visible)
                return at
        }
        return null
    }
    function itemTitled(item: Item, rowTitle: string): Item {
        for (let at = 0; at < item.children.length; ++at) {
            const child = item.children[at]
            const found = isTitled(child, rowTitle) ? child : itemTitled(child, rowTitle)
            if (found !== null)
                return found
        }
        return null
    }
    function unfolded(item: Item, rowTitle: string): Item {
        if (unfoldedOne)
            return null
        for (let at = 0; at < item.children.length; ++at) {
            const child = item.children[at]
            if (!child.visible)
                continue
            const row = child as SettingsRow
            if (row?.holds.includes(rowTitle) && row.clickable && !row.expanded) {
                unfoldedOne = true
                row.clicked()
                return shownTitled(row, rowTitle)
            }
            const inner = unfolded(child, rowTitle)
            if (inner !== null)
                return inner
        }
        return null
    }
    function shownTitled(item: Item, rowTitle: string): Item {
        for (let at = 0; at < item.children.length; ++at) {
            const child = item.children[at]
            if (!child.visible)
                continue
            if (isTitled(child, rowTitle))
                return child
            const row = child as SettingsRow
            if (row !== null && row.detail !== null && !row.expanded)
                continue
            const inner = shownTitled(child, rowTitle)
            if (inner !== null)
                return inner
        }
        return null
    }

    onVisibleChanged: if (visible && waiting.running && following === null) look()

    Timer {
        id: waiting
        onTriggered: reveal.timedOut()
    }
    Connections {
        target: reveal.column
        enabled: waiting.running
        function onImplicitHeightChanged(): void {
            if (reveal.following === null)
                reveal.look()
            else
                reveal.follow()
        }
        function onVisibleChanged(): void {
            if (reveal.following === null)
                reveal.look()
        }
    }
    Connections {
        target: reveal.keys
        enabled: waiting.running
        function onSteered(): void { reveal.giveWay() }
    }
    RowFlash {
        id: flasher
        readonly property RoundedBox shape: parent as RoundedBox
        anchors.fill: parent
        settled: reveal.page.fadedIn && reveal.stack.leavingPage === null && !reveal.scroller.gliding
        topLeftRadius: shape?.topLeftRadius ?? 0
        topRightRadius: shape?.topRightRadius ?? 0
        bottomLeftRadius: shape?.bottomLeftRadius ?? 0
        bottomRightRadius: shape?.bottomRightRadius ?? 0
    }
    MouseArea {
        anchors.fill: parent
        enabled: waiting.running
        acceptedButtons: Qt.AllButtons
        onPressed: mouse => {
            reveal.stop()
            mouse.accepted = false
        }
        onWheel: wheel => {
            reveal.stop()
            wheel.accepted = false
        }
    }
}
