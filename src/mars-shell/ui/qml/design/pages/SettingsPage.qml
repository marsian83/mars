pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: page

    property string error
    property string failedThing
    property string title
    property string glyph
    property bool titled: true
    property bool listShown: true
    property bool saveBarShown: false
    property bool unreached: false
    readonly property bool online: internetTopic.data.online !== false
    readonly property bool byKeys: keys.on
    property bool landingOwed: false
    property int retries: 0
    readonly property int firstRetryMs: 5000
    readonly property int longestRetryMs: 300000
    property real reach: 0
    property var lastSent: ({})
    readonly property int revealWaitMs: 1500
    readonly property int revealSteadyMs: Tokens.revealSteadyMs
    default property alias rows: content.data
    property alias head: headBox.data
    property alias titleTrail: titleTrailBox.data
    property alias aside: asideBox.data
    property alias subpages: stack.pageItems
    readonly property ScrollBox scroller: list
    readonly property string wantedRow: revealState.title
    readonly property Item pin: pinBox
    readonly property real pinLine: edges.fade
    readonly property real contentWidth: Math.min(width - 2 * Tokens.settingsPaneX, Tokens.settingsContentMax)
    readonly property real headTop: pageTitle.visible ? pageTitle.y + pageTitle.height + Tokens.groupGap : Tokens.settingsPaneX
    readonly property real inset: Math.round((width - contentWidth) / 2)
    signal endReached()
    signal askedAgain()

    function run(verb: string, args: var, then: var): void {
        runFor(verb, verb, args, then)
    }
    function runFor(thing: string, verb: string, args: var, then: var): void {
        Core.call(verb, args, replyCallback(thing, then))
    }
    function launch(verb: string, args: var, then: var): void {
        Launch.call(verb, args, replyCallback(verb, then))
    }
    function replyCallback(thing: string, then: var): var {
        if (failedThing === thing)
            showFailure("", "")
        const sent = (lastSent[thing] ?? 0) + 1
        lastSent[thing] = sent
        return (ok, reply) => {
            if (!ok && page.lastSent[thing] === sent)
                page.showFailure(thing, Format.failure(reply))
            if (then)
                then(ok, reply)
        }
    }
    function showFailure(thing: string, failure: string): void {
        failedThing = thing
        error = failure
    }
    function enter(name: string): void {
        stack.enter(name)
    }
    function stepBack(): bool {
        return stack.stepBack()
    }
    function showMain(): void {
        stopRevealing()
        stack.startAt("main")
    }
    function landKeys(): void {
        landingOwed = !visible
        if (visible)
            keys.land(stack.currentPage, false)
    }
    function subpageWith(rowTitle: string): SettingsSubpage {
        for (let at = 0; at < stack.pageItems.length; ++at) {
            const subpage = stack.pageItems[at] as SettingsSubpage
            if (subpage && itemTitled(subpage.column, rowTitle) !== null)
                return subpage
        }
        return null
    }
    function reveal(rowTitle: string): void {
        stopRevealing()
        if (rowTitle === "")
            return
        showHolderOf(rowTitle)
        revealState.title = rowTitle
        revealTimer.interval = revealWaitMs
        revealTimer.start()
        lookForRow()
    }
    function showHolderOf(rowTitle: string): void {
        const subpage = subpageWith(rowTitle)
        if (subpage === null) {
            stack.home()
            return
        }
        revealState.column = subpage.column
        revealState.scroller = subpage.scroller
        stack.enter(subpage.name)
    }
    function stopRevealing(): void {
        revealTimer.stop()
        revealState.title = ""
        revealState.unfoldedOne = false
        revealState.following = null
        revealState.column = content
        revealState.scroller = list
    }
    function lookForRow(): void {
        if (!visible)
            return
        const found = shownTitled(revealState.column, revealState.title) ?? unfolded(revealState.column, revealState.title)
        if (found === null) {
            flashInPlace(shownTitled(asideBox, revealState.title))
            return
        }
        revealState.following = found
        revealState.scroller.reveal(found, true)
        flashOver(found)
        revealTimer.interval = revealSteadyMs
        revealTimer.restart()
    }
    function flashInPlace(item: Item): void {
        if (item === null)
            return
        flashOver(item)
        stopRevealing()
    }
    function followRow(): void {
        if (!revealState.following.visible) {
            stopRevealing()
            return
        }
        revealState.scroller.reveal(revealState.following, true)
        revealTimer.restart()
    }
    function revealTimedOut(): void {
        if (revealState.following === null) {
            const near = nearestShown(revealState.title)
            if (near !== null)
                revealState.scroller.reveal(near, true)
            else
                revealState.scroller.toTop()
        }
        stopRevealing()
    }
    function flashOver(item: Item): void {
        flasher.parent = (item as SettingsRow)?.flashArea ?? (item as Header)?.flashArea
        flasher.play()
    }
    function nearestShown(rowTitle: string): Item {
        const hidden = itemTitled(revealState.column, rowTitle)
        for (let at = hidden?.parent ?? null; at !== null && at !== revealState.column; at = at.parent) {
            if (at.visible)
                return at
        }
        return null
    }
    function itemTitled(item: Item, rowTitle: string): Item {
        for (let at = 0; at < item.children.length; ++at) {
            const child = item.children[at]
            if ((child as SettingsRow)?.title === rowTitle || (child as Header)?.text === rowTitle)
                return child
            const inner = itemTitled(child, rowTitle)
            if (inner !== null)
                return inner
        }
        return null
    }
    function unfolded(item: Item, rowTitle: string): Item {
        if (revealState.unfoldedOne)
            return null
        for (let at = 0; at < item.children.length; ++at) {
            const child = item.children[at]
            if (!child.visible)
                continue
            const row = child as SettingsRow
            if (row?.holds.includes(rowTitle) && row.clickable && !row.expanded) {
                revealState.unfoldedOne = true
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
            if ((child as SettingsRow)?.title === rowTitle || (child as Header)?.text === rowTitle)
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

    Keys.onTabPressed: event => event.accepted = keys.goOn(1)
    Keys.onBacktabPressed: event => event.accepted = keys.goOn(-1)
    Keys.onPressed: event => event.accepted = keys.steer(event.key)
    onVisibleChanged: {
        if (visible && landingOwed)
            landKeys()
        if (!visible)
            stopRevealing()
        else if (revealState.title !== "" && revealState.following === null)
            lookForRow()
    }

    onUnreachedChanged: if (!unreached) retries = 0
    onOnlineChanged: {
        retries = 0
        if (online && unreached)
            askedAgain()
    }
    Topic { id: internetTopic; name: page.unreached ? "internet" : "" }
    Timer {
        running: page.unreached && internetTopic.ready && page.online && page.visible
        repeat: true
        interval: Math.min(page.longestRetryMs, page.firstRetryMs * Math.pow(2, page.retries))
        onTriggered: {
            page.retries += 1
            page.askedAgain()
        }
    }

    PageKeys { id: keys; window: page.visible ? page.Window.window : null; stack: stack }
    QtObject {
        id: revealState
        property string title
        property bool unfoldedOne: false
        property Item following: null
        property Item column: content
        property ScrollBox scroller: list
    }
    Timer {
        id: revealTimer
        onTriggered: page.revealTimedOut()
    }
    Connections {
        target: revealState.column
        enabled: revealTimer.running
        function onImplicitHeightChanged(): void {
            if (revealState.following === null)
                page.lookForRow()
            else
                page.followRow()
        }
    }
    Connections {
        target: page.Window.window
        enabled: revealTimer.running
        function onActiveFocusItemChanged(): void {
            if (page.activeFocus)
                page.stopRevealing()
        }
    }
    RowFlash {
        id: flasher
        readonly property RoundedBox shape: parent as RoundedBox
        anchors.fill: parent
        topLeftRadius: shape?.topLeftRadius ?? 0
        topRightRadius: shape?.topRightRadius ?? 0
        bottomLeftRadius: shape?.bottomLeftRadius ?? 0
        bottomRightRadius: shape?.bottomRightRadius ?? 0
    }

    Pages {
        id: stack
        anchors.fill: parent
        mainName: page.title
        Page {
            height: stack.height
            PageTitle {
                id: pageTitle
                x: page.inset + Tokens.pad
                y: Tokens.settingsPaneX
                visible: page.titled && page.title !== ""
                glyph: page.glyph
                text: page.title
            }
            Item {
                id: titleTrailBox
                z: 1
                x: page.inset + page.contentWidth - width
                y: pageTitle.y + (pageTitle.height - height) / 2
                width: childrenRect.x + childrenRect.width
                height: childrenRect.y + childrenRect.height
                visible: pageTitle.visible
            }
            Item {
                id: headBox
                x: page.inset
                y: pageTitle.visible && height === 0 ? pageTitle.y + pageTitle.height : page.headTop
                width: page.contentWidth
                height: childrenRect.y + childrenRect.height
            }
            Txt {
                id: banner
                x: page.inset + Tokens.pad
                y: headBox.y + headBox.height
                width: Math.min(page.contentWidth - 2 * Tokens.pad, Tokens.readWidth)
                topPadding: Tokens.pad
                visible: text !== ""
                role: "danger"
                wrapMode: Text.Wrap
                text: page.error
            }
            QuietLine {
                id: unreachedLine
                x: page.inset + Tokens.pad
                y: banner.y + (banner.visible ? banner.implicitHeight : 0)
                width: banner.width
                above: Tokens.pad
                shown: page.unreached && internetTopic.ready
                glyph: Tokens.glyphOffline
                text: page.online ? "Couldn’t load everything · trying again" : "Offline · connect to the internet to see the rest"
            }
            MouseArea {
                z: 1
                y: edges.y
                width: page.width
                height: edges.hold
                enabled: edges.hold > 0
                acceptedButtons: Qt.AllButtons
                hoverEnabled: true
                Item {
                    id: pinBox
                    x: page.inset
                    y: edges.fade
                    width: page.contentWidth
                    height: childrenRect.height
                }
            }
            FadeEdges {
                id: edges
                y: unreachedLine.y + unreachedLine.height
                width: page.width
                height: page.height - y
                fade: Tokens.groupGap
                hold: pinBox.height > 0 ? fade + pinBox.height : 0
                ScrollBox {
                    id: list
                    anchors.fill: parent
                    maxHeight: height
                    followsFocus: page.byKeys
                    coveredAbove: Math.max(edges.fade, edges.hold)
                    coveredBelow: edges.fade + (page.saveBarShown ? Tokens.saveBarRoom : 0)
                    visible: page.listShown
                    reach: page.reach
                    onEndReached: page.endReached()
                    Column {
                        id: content
                        x: page.inset
                        width: page.contentWidth
                        topPadding: edges.fade
                        bottomPadding: Tokens.settingsPaneBottom + (page.saveBarShown ? Tokens.saveBarRoom : 0)
                    }
                }
            }
        }
    }
    Item {
        id: asideBox
        anchors.fill: parent
    }
    MouseArea {
        anchors.fill: parent
        enabled: revealTimer.running
        acceptedButtons: Qt.AllButtons
        onPressed: mouse => {
            page.stopRevealing()
            mouse.accepted = false
        }
        onWheel: wheel => {
            page.stopRevealing()
            wheel.accepted = false
        }
    }
}
