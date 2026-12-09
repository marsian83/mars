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
    signal continued()

    readonly property list<var> news: plan?.news ?? []
    readonly property list<var> packages: plan?.packages ?? []
    readonly property bool newsBlocks: news.some(note => note.blocking === true && !handled.includes(note.id))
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
        present()
    }
    function fail(asked: string, words: string): void {
        kind = asked
        loading = false
        running = false
        problem = words
        present()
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
        const first = plan.systemFirst
        if (first !== null)
            return `Installing ${plan.title} updates your system first: ${Format.count(first.count, "package", "packages")}, ${Format.bytes(first.download)}, ${first.restart ? "restart needed" : "no restart needed"}`
        const parts = [Format.count(packages.length, "package", "packages")]
        if (plan.download > 0)
            parts.push(`${Format.bytes(plan.download)} to download`)
        if (plan.installedDelta < 0)
            parts.push(`frees ${Format.bytes(-plan.installedDelta)}`)
        return parts.join(" · ")
    }
    function spaceWords(): string {
        const needed = plan.download + Math.max(0, plan.installedDelta)
        return `There isn't enough free space. This needs ${Format.bytes(needed)} and ${Format.bytes(plan.free)} is free.`
    }

    title: heading()
    firstFocus: canContinue ? continueButton : cancelButton

    Txt {
        width: parent.width
        visible: text !== ""
        role: "sub"
        wrapMode: Text.Wrap
        text: sheet.summary()
    }
    Txt {
        width: parent.width
        visible: sheet.plan !== null && sheet.plan.systemFirst === null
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
        text: visible ? sheet.spaceWords() : ""
    }
    Txt {
        width: parent.width
        visible: sheet.plan !== null && !sheet.plan.newsChecked
        role: "caption"
        text: "Couldn't check Arch news"
    }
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
    PackageFold {
        id: packageFold
        width: parent.width
        visible: sheet.packages.length > 0
        text: "Packages"
        open: sheet.listOpen
        model: sheet.packages
        onToggled: sheet.listOpen = !sheet.listOpen
        delegate: PlanPackage {
            required property var modelData
            width: packageFold.lineWidth
            piece: modelData
        }
    }
    Txt {
        width: parent.width
        visible: sheet.problem !== ""
        role: "danger"
        wrapMode: Text.Wrap
        text: sheet.problem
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
            enabled: !sheet.newsBlocks && !sheet.running
            kind: "primary"
            text: "Continue"
            onClicked: sheet.continued()
        }
    ]
}
