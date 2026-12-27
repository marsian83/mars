pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property bool seen: OnScreen.shown
    readonly property int shownAtFirst: 3
    readonly property var grew: facts.disk?.grew ?? null
    property bool failed: false
    property bool allSafe: false
    readonly property var homeTrash: (trashTopic.data.trashes ?? []).find(trash => !trash.top) ?? null
    readonly property int trashed: homeTrash?.count ?? 0
    readonly property bool folded: !allSafe && facts.safe.length > shownAtFirst + 1
    readonly property var safeShown: folded ? facts.safe.slice(0, shownAtFirst) : facts.safe
    readonly property var safeHidden: folded ? facts.safe.slice(shownAtFirst) : []
    property var safeBefore: []

    function diskTold(disk: var): void {
        failed = disk.failed === true
        if (failed) {
            facts.disk = null
            facts.rows = []
        } else if (disk.total !== undefined)
            facts.disk = disk
    }
    function rowsTold(): void {
        if (rowsTopic.list.length > 0)
            facts.rows = rowsTopic.list
    }
    function hasFocus(row: Item): bool {
        for (let item = row ? page.Window.activeFocusItem : null; item; item = item.parent)
            if (item === row)
                return true
        return false
    }
    function showAllSafe(): void {
        const first = safeHidden[0]
        const byKeyboard = hasFocus(moreRow)
        allSafe = true
        if (byKeyboard)
            Qt.callLater(() => (safeGroup.rowOf(first) as SafeRow)?.takeFocus())
    }
    function keepFocus(shown: var): void {
        const at = safeBefore.findIndex(key => !shown.includes(key) && hasFocus(safeGroup.rowOf(key)))
        const next = safeBefore.slice(at + 1).concat(safeBefore.slice(0, at).reverse()).find(key => shown.includes(key))
        if (at >= 0 && next)
            Qt.callLater(() => (safeGroup.rowOf(next) as SafeRow)?.takeFocus())
        if (safeBefore.length > 0)
            removal.rowsMoved()
        safeBefore = shown
    }
    function tryAgain(): void {
        run("storage.count", {}, null)
    }

    onSafeShownChanged: keepFocus(safeShown)
    onSeenChanged: if (!seen) removal.trashTrouble = ""
    aside: ConfirmDialog { id: asking; objectName: "storage.ask" }
    listShown: facts.known || failed

    Topic {
        name: page.seen ? "storage.disk" : ""
        onChanged: if (ready) page.diskTold(data)
    }
    Topic {
        id: rowsTopic
        name: page.seen ? "storage.rows" : ""
        onListChanged: Qt.callLater(page.rowsTold)
    }
    Topic {
        name: page.seen ? "storage.drive" : ""
        onChanged: if (ready) facts.drive = data ?? {}
    }
    Topic {
        id: trashTopic
        name: page.seen && facts.safe.includes("trash") ? "trash.summary/all" : ""
    }
    StorageFacts { id: facts }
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
        keyed: facts.known && !facts.disk.counting && facts.disk.safe_bytes > 0
        line: facts.known ? words.heroLine(facts.disk, facts.fromBefore, facts.safe.length > 0) : ""
    }
    Gap { visible: page.grew !== null }
    SettingsGroup {
        visible: page.grew !== null
        SettingsRow {
            objectName: "storage.grew"
            size: "tall"
            title: page.grew !== null ? words.grewTitle(page.grew) : ""
            sub: page.grew !== null ? words.grewSub(page.grew) : ""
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
            id: moreRow
            objectName: "storage.more"
            visible: page.folded
            size: "tall"
            title: `${page.safeHidden.length} more`
            sub: page.safeHidden.map(id => words.title(facts.row(id))).join(", ")
            clickable: true
            focusable: true
            chevron: true
            onClicked: page.showAllSafe()
        }
    }
    Header { visible: facts.look.length > 0; text: "Worth a look" }
    StorageGroup {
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
    Biggest { keys: facts.big }
    Header { visible: facts.rest.length > 0; text: "Everything else" }
    Biggest { keys: facts.rest }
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
