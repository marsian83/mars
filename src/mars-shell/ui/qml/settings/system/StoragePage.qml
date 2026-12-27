pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property bool seen: OnScreen.shown
    readonly property int shownAtFirst: 3
    readonly property real longestCount: 888.8e9
    readonly property var grew: facts.grew
    readonly property var rowGroups: [safeGroup, lookGroup, bigGroup, restGroup]
    readonly property Item firstGroup: rowGroups.find(group => group.visible) ?? null
    property bool failed: false
    property bool allSafe: false
    readonly property var homeTrash: (trashTopic.data.trashes ?? []).find(trash => !trash.top) ?? null
    readonly property int trashed: homeTrash?.count ?? 0
    readonly property bool folded: !allSafe && facts.safe.length > shownAtFirst + 1
    readonly property var safeShown: folded ? facts.safe.slice(0, shownAtFirst) : facts.safe
    readonly property var safeHidden: folded ? facts.safe.slice(shownAtFirst) : []
    property bool safeWereShown: false
    readonly property bool readsFurtherDown: firstGroup !== null && scroller.viewTop > scroller.topOf(firstGroup)
    readonly property bool handsOn: rowGroups.some(group => group.pointed || byKeys && ListKeys.holds(group, Window.activeFocusItem))

    function told(): void {
        if (!diskTopic.ready)
            return
        failed = diskTopic.data.failed === true
        if (failed)
            facts.take(null, [])
        else if (diskTopic.data.total !== undefined)
            facts.take(diskTopic.data, rowsTopic.list.length > 0 ? rowsTopic.list : facts.rows)
    }
    function showAllSafe(): void {
        const first = safeHidden[0]
        allSafe = true
        if (byKeys)
            Qt.callLater(() => (safeGroup.rowOf(first) as SafeRow)?.takeFocus())
    }
    function safeRowsMoved(): void {
        if (safeWereShown)
            removal.rowsMoved()
        safeWereShown = safeShown.length > 0
    }
    function heroLine(disk: var): string {
        return disk === null ? "" : words.heroLine(disk, facts.fromBefore, facts.safe.length > 0)
    }
    function tryAgain(): void {
        run("storage.count", {}, null)
    }

    onSafeShownChanged: safeRowsMoved()
    onSeenChanged: if (!seen) removal.trashTrouble = ""
    aside: ConfirmDialog { id: asking; objectName: "storage.ask" }
    listShown: facts.known || failed

    Topic {
        id: diskTopic
        name: page.seen ? "storage.disk" : ""
        onChanged: Qt.callLater(page.told)
    }
    Topic {
        id: rowsTopic
        name: page.seen ? "storage.rows" : ""
        onListChanged: Qt.callLater(page.told)
    }
    Topic {
        name: page.seen ? "storage.drive" : ""
        onChanged: if (ready) facts.drive = data ?? {}
    }
    Topic {
        id: trashTopic
        name: page.seen && facts.safe.includes("trash") ? "trash.summary/all" : ""
    }
    StorageFacts { id: facts; isHeld: page.handsOn || page.readsFurtherDown }
    StorageWords { id: words }
    StorageRemoval {
        id: removal
        host: page
        facts: facts
        words: words
        confirm: asking
        followed: page.seen
        trashPath: page.homeTrash?.path ?? ""
        trashed: page.trashed
        onTrashedChanged: if (trashed === 0) emptying = false
    }
    RowAccordion {
        id: accordion
        box: page.scroller
    }

    EmptyState {
        visible: page.failed
        tone: "danger"
        heading: "Couldn’t count what’s on the disk"
        actions: Button {
            kind: "primary"
            text: "Try Again"
            onClicked: page.tryAgain()
        }
    }
    SpaceHero {
        visible: facts.known
        free: facts.disk?.free ?? 0
        total: facts.disk?.total ?? 0
        safe: facts.disk?.safe_bytes ?? 0
        low: facts.disk?.low === true
        keyed: facts.settled && facts.disk.safe_bytes > 0
        line: page.heroLine(facts.disk)
        longestLine: facts.known && facts.keepsRoom ? words.heroLine(Object.assign({}, facts.disk, { counting: true, counted_bytes: page.longestCount, counted_at: facts.keptFrom }), facts.keptFrom !== null, facts.safe.length > 0) : line
    }
    Gap { visible: page.grew !== null }
    SettingsGroup {
        visible: page.grew !== null
        SettingsRow {
            objectName: "storage.grew"
            size: "tall"
            title: page.grew !== null ? words.grewTitle(page.grew) : ""
            sub: page.grew !== null ? words.grewSub(page.grew, facts.disk.counting) : ""
            subNum: true
            subLines: 2
        }
    }
    Header { visible: facts.safe.length > 0; text: "Safe to remove" }
    StorageGroup {
        id: safeGroup
        keys: page.safeShown
        delegate: Component {
            SafeRow {
                id: safeRow
                required property int index
                transform: Resorted { item: safeRow; index: safeRow.index }
                facts: facts
                words: words
                removal: removal
                more: key === "trash" && page.trashed > 0 ? Format.count(page.trashed, "item", "items") : ""
            }
        }
        SettingsRow {
            objectName: "storage.more"
            visible: page.folded
            size: "tall"
            title: `${page.safeHidden.length} more`
            sub: page.safeHidden.map(id => words.title(facts.row(id))).join(", ")
            clickable: true
            chevron: true
            onClicked: page.showAllSafe()
        }
    }
    Header { visible: facts.look.length > 0; text: "Worth a look" }
    StorageGroup {
        id: lookGroup
        keys: facts.look
        delegate: Component {
            LookRow {
                facts: facts
                words: words
                host: page
                accordion: accordion
                seen: page.seen
            }
        }
    }
    component Biggest: StorageGroup {
        delegate: Component {
            BigRow {
                id: bigRow
                required property int index
                transform: Resorted { item: bigRow; index: bigRow.index }
                facts: facts
                words: words
                host: page
                accordion: accordion
                seen: page.seen
            }
        }
    }
    Header { visible: facts.big.length > 0; text: "Biggest things" }
    Biggest { id: bigGroup; keys: facts.big }
    Header { visible: facts.rest.length > 0; text: "Everything else" }
    Biggest { id: restGroup; keys: facts.rest }
    Header { visible: driveGroup.visible; text: "This drive" }
    SettingsGroup {
        id: driveGroup
        visible: facts.known && (facts.parts.length > 0 || facts.health !== null)
        Item {
            objectName: "storage.split"
            visible: facts.parts.length > 0
            width: parent.width
            height: split.height + 2 * Tokens.pad
            DriveSplit {
                id: split
                x: Tokens.pad
                y: Tokens.pad
                width: parent.width - 2 * Tokens.pad
                parts: facts.parts.map(part => Object.assign({ name: words.partName(part.kind) }, part))
            }
        }
        SettingsRow {
            objectName: "storage.health"
            visible: facts.health !== null
            size: "tall"
            title: "Health"
            sub: words.healthSub(facts.health)
            subError: facts.health !== null && facts.health.state !== "good"
            subNum: true
            subLines: 2
            value: words.healthWord(facts.health)
        }
    }
}
