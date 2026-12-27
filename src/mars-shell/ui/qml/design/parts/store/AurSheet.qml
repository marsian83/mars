pragma ComponentBehavior: Bound
import QtQuick

WindowDialog {
    id: sheet

    property var plan: null
    property bool running: false
    property string problem
    property string scriptFor
    property string scriptCommit
    property list<var> scriptFiles
    property bool scriptLoading: false
    property string scriptProblem
    signal continued()

    readonly property list<var> packages: plan?.firstAur ?? []
    readonly property bool updatesAll: plan?.kind === "update_all"

    function show(given: var): void {
        plan = given
        running = false
        problem = ""
        scriptFor = ""
        scriptFiles = []
        if (isOpen)
            firstFocus.forceActiveFocus()
        else
            open()
    }
    function toggleScript(name: string): void {
        if (scriptFor === name) {
            scriptFor = ""
            return
        }
        scriptFor = name
        scriptCommit = ""
        scriptFiles = []
        scriptProblem = ""
        scriptLoading = true
        Core.call("store.script", { package: name }, (ok, reply) => sheet.takeScript(name, ok, reply))
    }
    function takeScript(name: string, ok: bool, reply: var): void {
        if (scriptFor !== name)
            return
        scriptLoading = false
        if (!ok) {
            scriptProblem = Format.failure(reply)
            return
        }
        const pinned = packages.find(piece => piece.package === name)?.commit
        if (pinned && pinned !== reply.commit) {
            scriptProblem = "The AUR version changed. Cancel and start again to review the new build files."
            return
        }
        scriptCommit = reply.commit ?? ""
        scriptFiles = reply.files ?? []
    }
    function packageWords(piece: var): string {
        const named = packages.length > 1 || updatesAll ? `${piece.package}: ` : ""
        const by = (piece.maintainer ?? "") !== "" ? `Community package by ${piece.maintainer}.` : "Community package with no maintainer."
        const match = piece.vaur_match === true ? " Build files exactly match VAUR’s reviewed copies." : ""
        return `${named}${by} Runs a build script on this computer.${match}`
    }

    title: updatesAll ? `Update all adds ${Format.count(packages.length, "new package", "new packages")}` : `Install ${plan?.title ?? ""}`.trim()
    cardWidth: scriptFor !== "" ? Tokens.storeScriptWidth : Tokens.windowDialogWidth
    firstFocus: installButton

    Repeater {
        model: sheet.packages
        delegate: Column {
            id: entry
            required property var modelData
            readonly property string name: modelData.package ?? ""
            readonly property bool showing: sheet.scriptFor === name
            width: sheet.cardWidth
            spacing: Tokens.controlGap

            Txt {
                width: parent.width
                role: "sub"
                wrapMode: Text.Wrap
                text: sheet.packageWords(entry.modelData)
            }
            Button {
                kind: "link"
                text: entry.showing ? "Hide script" : "View script"
                onClicked: sheet.toggleScript(entry.name)
            }
            ScriptFiles {
                width: parent.width
                visible: entry.showing
                commit: sheet.scriptCommit
                files: entry.showing ? sheet.scriptFiles : []
                loading: entry.showing && sheet.scriptLoading
                problem: entry.showing ? sheet.scriptProblem : ""
            }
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
            spinning: sheet.running
        }
    ]
    buttons: [
        Button {
            kind: "plain"
            filled: true
            text: "Cancel"
            onClicked: sheet.dismiss()
        },
        Button {
            id: installButton
            enabled: !sheet.running
            kind: "primary"
            text: sheet.updatesAll ? "Continue" : "Install"
            onClicked: sheet.continued()
        }
    ]
}
