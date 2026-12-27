pragma ComponentBehavior: Bound
import QtQuick

WindowDialog {
    id: sheet

    property string kind
    property var plan: null
    property bool loading: false
    property bool running: false
    property string problem
    property string note
    property list<string> handled
    property bool listOpen: false
    property list<var> news
    property list<var> aurUpdates
    property list<string> chosenAur
    signal continued()
    signal aurPicked(bases: list<string>)

    readonly property list<var> packages: plan?.packages ?? []
    readonly property list<var> removes: plan?.removes ?? []
    readonly property list<var> packageLines: removes.map(blocker => ({ name: blocker.name, to: blocker.version, reason: "blocks" })).concat(packages)
    readonly property bool newsBlocks: news.some(note => note.blocking === true && !handled.includes(note.id))
    readonly property bool aurSpoken: aurUpdates.length > 0 || (plan?.aurUnread ?? []).length > 0
                                      || plan?.aurChecked === false || plan?.aurChecking === true
    readonly property bool nothingPlanned: kind === "update_all" && plan !== null && packages.length === 0
    readonly property bool reposCurrent: kind === "update_all" && plan !== null
                                         && !packages.some(piece => piece.source !== "aur" && piece.reason === "update")
    readonly property bool nothingToDo: reposCurrent && chosenAur.length === 0
    readonly property bool selectionPlanned: plan !== null && chosenAur.length === plan.aurChosen.length
                                              && chosenAur.every(base => plan.aurChosen.includes(base))
    readonly property bool canContinue: plan !== null && plan.enoughSpace

    function present(): void {
        if (isOpen)
            firstFocus.forceActiveFocus()
        else
            open()
    }
    function wait(asked: string): void {
        kind = asked
        plan = null
        news = []
        aurUpdates = []
        chosenAur = []
        loading = true
        running = false
        problem = ""
        present()
    }
    function show(given: var): void {
        kind = given.kind
        plan = given
        loading = false
        running = false
        problem = ""
        handled = []
        listOpen = false
        news = given.news
        offerAur(given)
        present()
    }
    function offerAur(given: var): void {
        plan = given
        aurUpdates = given.aurUpdates
        chosenAur = given.aurUpdates.filter(waiting => waiting.selected === true).map(waiting => waiting.base)
    }
    function revise(given: var): void {
        plan = given
    }
    function fail(asked: string, words: string): void {
        kind = asked
        plan = null
        loading = false
        running = false
        problem = words
        present()
    }
    function chooseAur(bases: list<string>): void {
        if (running)
            return
        chosenAur = bases
        problem = ""
        aurPicked(bases)
    }
    function revealFocused(item: Item): void {
        for (let at = item; at !== null; at = at.parent) {
            if (at === parts) {
                box.reveal(item, false)
                return
            }
        }
    }
    function markRead(id: string): void {
        if (!handled.includes(id))
            handled = handled.concat([id])
        Core.call("store.news_read", { id: id }, Core.logged("store: mark Arch news read"))
    }
    function heading(): string {
        const name = plan?.title ?? ""
        switch (kind) {
        case "update_all": return "Update all"
        case "repair": return "Finish the last update"
        case "remove": return `Remove ${name}`.trim()
        }
        return `Install ${name}`.trim()
    }
    function summary(): string {
        if (plan === null)
            return loading ? "Getting ready" : ""
        if (nothingPlanned)
            return aurSpoken ? "Everything else is up to date" : "Everything is up to date"
        const first = plan.systemFirst
        if (first !== null && first.count > 0)
            return `Installing ${plan.title} updates your system first: ${Format.count(first.count, "package", "packages")}, ${Format.bytes(first.download)}, ${first.restart ? "restart needed" : "no restart needed"}`
        const parts = [Format.count(packages.length, "package", "packages")]
        if (plan.download > 0)
            parts.push(`${Format.bytes(plan.download)} to download`)
        if (plan.installedDelta < 0)
            parts.push(`frees ${Format.bytes(-plan.installedDelta)}`)
        return parts.join(" · ")
    }
    function replacesWords(): string {
        const replaced = plan?.replaces ?? []
        return replaced.length === 0 ? "" : `Replaces ${Format.names(replaced, replaced.length)}`
    }
    function blockerWords(blocker: var): string {
        const needs = blocker.goes ? `It needs ${blocker.blocks}, which this update removes.` : `It needs an older ${blocker.blocks}.`
        const after = blocker.app ? "Your files stay, and you can try installing it again after the update."
                                  : "None of your package sources has it, and nothing that stays needs it."
        return `${needs} ${after}`
    }
    function servicesWords(): string {
        const started = plan?.services?.start ?? []
        if (started.length === 0)
            return ""
        return started.length === 1 ? "Starts a background service" : `Starts ${started.length} background services`
    }
    function spaceWords(given: var): string {
        const needed = given.download + Math.max(0, given.installedDelta)
        return `There isn't enough free space. This needs ${Format.bytes(needed)} and ${Format.bytes(given.free)} is free.`
    }

    title: heading()
    cardWidth: aurUpdates.length > 0 ? Math.max(Tokens.windowDialogWidth, Math.min(Tokens.storeScriptWidth, cardMost)) : Tokens.windowDialogWidth
    firstFocus: canContinue && !nothingToDo ? continueButton : cancelButton

    ScrollBox {
        id: box
        x: -Tokens.disclosureOverhang
        width: sheet.cardWidth + 2 * Tokens.disclosureOverhang
        maxHeight: sheet.bodyMost

        Column {
            id: parts
            x: Tokens.disclosureOverhang
            width: sheet.cardWidth
            spacing: Tokens.fieldGap

            Txt {
                width: parent.width
                visible: text !== ""
                role: "sub"
                wrapMode: Text.Wrap
                text: sheet.summary()
            }
            Txt {
                width: parent.width
                visible: sheet.plan?.vaurMatched === true && sheet.selectionPlanned
                role: "sub"
                wrapMode: Text.Wrap
                text: "All AUR build files exactly match VAUR’s reviewed copies."
            }
            Txt {
                width: parent.width
                visible: text !== ""
                role: "sub"
                wrapMode: Text.Wrap
                text: sheet.replacesWords()
            }
            Txt {
                width: parent.width
                visible: text !== ""
                role: "sub"
                wrapMode: Text.Wrap
                text: sheet.servicesWords()
            }
            Txt {
                width: parent.width
                visible: sheet.plan !== null && sheet.plan.systemFirst === null && (!sheet.nothingPlanned || sheet.aurUpdates.length > 0)
                role: "sub"
                text: sheet.plan?.restart ? "Restart needed" : "No restart needed"
            }
            Txt {
                width: parent.width
                visible: text !== ""
                role: "sub"
                wrapMode: Text.Wrap
                text: sheet.note
            }
            Txt {
                width: parent.width
                visible: sheet.plan !== null && !sheet.plan.enoughSpace
                role: "danger"
                wrapMode: Text.Wrap
                text: visible ? sheet.spaceWords(sheet.plan) : ""
            }
            Txt {
                width: parent.width
                visible: sheet.plan !== null && !sheet.plan.newsChecked
                role: "caption"
                text: "Couldn't check Arch news"
            }
            Repeater {
                model: sheet.removes
                delegate: PlanRemoval {
                    required property var modelData
                    width: sheet.cardWidth
                    name: modelData.name
                    words: sheet.blockerWords(modelData)
                }
            }
            Hairline { width: parent.width; visible: sheet.removes.length > 0 }
            Repeater {
                model: sheet.news
                delegate: NewsNote {
                    id: note
                    required property var modelData
                    width: sheet.cardWidth
                    visible: note.blocking || !note.handled
                    news: modelData
                    handled: sheet.handled.includes(modelData.id)
                    onOpened: sheet.markRead(note.modelData.id)
                    onDismissed: sheet.markRead(note.modelData.id)
                }
            }
            Txt {
                width: parent.width
                visible: sheet.plan?.aurWaits === true
                role: "caption"
                wrapMode: Text.Wrap
                text: "Updates from the AUR can go after this one"
            }
            PackageFold {
                id: packageFold
                width: parent.width
                visible: sheet.packages.length > 0
                text: "Packages"
                open: sheet.listOpen
                model: sheet.packageLines
                onToggled: sheet.listOpen = !sheet.listOpen
                delegate: PlanPackage {
                    required property var modelData
                    width: packageFold.lineWidth
                    piece: modelData
                }
            }
            AurUpdates {
                width: parent.width
                updates: sheet.aurUpdates
                unread: sheet.plan?.aurUnread ?? []
                checked: sheet.plan?.aurChecked ?? true
                checking: sheet.plan?.aurChecking ?? false
                chosen: sheet.chosenAur
                onPicked: bases => sheet.chooseAur(bases)
                onOpened: line => box.reveal(line, true)
            }
            Txt {
                width: parent.width
                visible: sheet.problem !== ""
                role: "danger"
                wrapMode: Text.Wrap
                text: sheet.problem
            }
        }
    }
    Connections {
        target: sheet.Window.window
        enabled: sheet.isOpen
        function onActiveFocusItemChanged(): void { sheet.revealFocused(sheet.Window.window.activeFocusItem) }
    }

    leading: [
        Spinner {
            anchors.verticalCenter: parent.verticalCenter
            spinning: sheet.loading || sheet.running
        }
    ]
    buttons: [
        Button {
            id: cancelButton
            kind: "plain"
            filled: true
            text: "Cancel"
            onClicked: sheet.dismiss()
        },
        Button {
            id: continueButton
            visible: sheet.canContinue
            enabled: !sheet.newsBlocks && !sheet.running && !sheet.nothingToDo
            kind: "primary"
            text: sheet.removes.length > 0 ? "Remove and Update" : "Continue"
            onClicked: sheet.continued()
        }
    ]
}
