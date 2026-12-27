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
    property bool fadedIn: true
    property bool unreached: false
    readonly property bool online: internetTopic.data.online !== false
    readonly property bool byKeys: keys.on
    property bool landingOwed: false
    property int retries: 0
    readonly property int revealWaitMs: 1500
    readonly property int firstRetryMs: 5000
    readonly property int longestRetryMs: 300000
    property real reach: 0
    property var lastSent: ({})
    default property alias rows: content.data
    property alias head: headBox.data
    property alias titleTrail: titleTrailBox.data
    property alias aside: asideBox.data
    property alias subpages: stack.pageItems
    readonly property ScrollBox scroller: list
    readonly property string wantedRow: finder.title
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
        finder.stop()
        stack.startAt("main")
    }
    function landKeys(): void {
        landingOwed = !visible
        if (!visible)
            return
        if (finder.running)
            finder.landKeys()
        else
            keys.land(stack.currentPage, false)
    }
    function holdsRow(column: Item, rowTitle: string): bool {
        return finder.itemTitled(column, rowTitle) !== null
    }
    function subpageWith(rowTitle: string): SettingsSubpage {
        for (let at = 0; at < stack.pageItems.length; ++at) {
            const subpage = stack.pageItems[at] as SettingsSubpage
            if (subpage && holdsRow(subpage.column, rowTitle))
                return subpage
        }
        return null
    }
    function reveal(rowTitle: string): void {
        finder.start(rowTitle)
    }

    Keys.onTabPressed: event => event.accepted = keys.goOn(1)
    Keys.onBacktabPressed: event => event.accepted = keys.goOn(-1)
    Keys.onPressed: event => event.accepted = keys.steer(event.key)
    onVisibleChanged: {
        if (visible && landingOwed)
            landKeys()
        if (!visible)
            finder.leave()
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
    RowReveal {
        id: finder
        anchors.fill: parent
        page: page
        keys: keys
        stack: stack
        mainColumn: content
        mainScroller: list
        aside: asideBox
    }
}
