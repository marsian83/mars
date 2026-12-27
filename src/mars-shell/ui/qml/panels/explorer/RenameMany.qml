pragma ComponentBehavior: Bound
import QtQuick

WindowDialog {
    id: renaming

    required property string window
    required property FileBrowser browser
    property list<string> paths: []
    property bool withFolders: false
    property string caseStyle: "keep"
    property string change: "name"
    property bool inside: false
    property bool perFolder: false
    property int openings: 0
    property int pieceAt: -1
    property var pieceShown: ({})
    property string notice: ""
    property int unanswered: 0
    property bool starting: false
    property bool runWhenShown: false

    readonly property string previewId: `${window}-rename-${openings}`
    readonly property Topic previewRows: Topic { name: renaming.visible ? `files.renaming/${Core.segment(renaming.previewId)}` : "" }
    readonly property Topic previewState: Topic { name: renaming.visible ? `files.renaming_state/${Core.segment(renaming.previewId)}` : "" }
    readonly property var preview: previewState.data
    readonly property var examples: preview.examples ?? ({})
    readonly property var having: preview.have ?? ({})
    readonly property int itemCount: preview.items ?? paths.length
    readonly property int changedCount: preview.changed ?? 0
    readonly property int badCount: preview.bad ?? 0
    readonly property string error: preview.error ?? ""
    readonly property bool capped: preview.capped === true
    readonly property bool numbered: field.pieces.some(entry => entry.piece === "number")
    readonly property bool settled: previewState.ready && preview.ready === true && !settle.running && unanswered === 0
    readonly property bool canRun: settled && preview.revision !== undefined && !starting
                                   && notice === "" && error === "" && !capped && badCount === 0 && changedCount > 0
    readonly property bool troubled: notice !== "" || error !== "" || capped || badCount > 0

    readonly property var labels: ({ name: "Old name", number: "Number", folder: "Folder name", taken: "Date taken",
                                     modified: "Date modified", camera: "Camera", picture_size: "Picture size",
                                     artist: "Artist", album: "Album", title: "Title", track: "Track" })
    readonly property var groups: [["name", "number", "folder"], ["taken", "modified"], ["camera", "picture_size"],
                                   ["artist", "album", "title", "track"]]
    readonly property var formats: [{ key: "day", name: "2026-10-03" }, { key: "day_time", name: "2026-10-03 09.14.22" },
                                    { key: "compact", name: "20261003_091422" }, { key: "long", name: "3 Oct 2026" }]
    readonly property var cases: [{ key: "keep", name: "Keep" }, { key: "lower", name: "lower" }, { key: "upper", name: "UPPER" },
                                  { key: "title", name: "Title" }, { key: "sentence", name: "Sentence" }]
    readonly property var changes: [{ key: "name", name: "Name" }, { key: "extension", name: "Extension" }, { key: "both", name: "Both" }]

    readonly property Menu insertMenu: Menu {}
    readonly property Menu pieceMenu: Menu { onClosed: renaming.pieceAt = -1 }
    readonly property Menu formatMenu: Menu {}
    readonly property Timer settle: Timer { interval: Tokens.renameSettleMs; onTriggered: renaming.send() }

    function freshPiece(kind: string): var {
        return ({ name: { piece: "name", find: "", replace: "", match_case: false, every: true, regex: false },
                  number: { piece: "number", start: 1, step: 1, digits: 2 },
                  taken: { piece: "taken", format: "day" },
                  modified: { piece: "modified", format: "day" } })[kind] ?? { piece: kind }
    }
    function ask(chosen: list<string>): void {
        paths = chosen
        withFolders = browser.chosenFiles.some(row => row.kind === "folder")
        caseStyle = "keep"
        change = "name"
        inside = false
        perFolder = false
        notice = ""
        unanswered = 0
        starting = false
        runWhenShown = false
        openings += 1
        field.reset([freshPiece("name")])
        open()
        send()
    }
    function currentRule(): var {
        return { pieces: field.pieces.filter(entry => field.isPill(entry) || entry.text !== ""), case: caseStyle, change: change,
                 inside: inside, per_folder: perFolder, hidden: browser.hiddenShown }
    }
    function send(): void {
        settle.stop()
        if (!isOpen)
            return
        const asked = previewId
        unanswered += 1
        Core.call("files.renaming_set", { id: asked, paths: Array.from(paths), rule: currentRule() }, (ok, reply) => {
            if (renaming.previewId !== asked)
                return
            renaming.unanswered -= 1
            renaming.notice = ok ? "" : Format.failure(reply)
        })
    }
    function sendSoon(): void {
        runWhenShown = false
        settle.restart()
    }
    function runOnceShown(): void {
        if (settled) {
            run()
            return
        }
        runWhenShown = true
        if (settle.running)
            send()
    }
    function run(): void {
        if (!canRun)
            return
        const asked = previewId
        starting = true
        Core.call("fileops.rename_many", { preview: asked, revision: preview.revision, window: window }, (ok, reply) => {
            if (renaming.previewId !== asked)
                return
            renaming.starting = false
            if (!ok) {
                renaming.notice = Format.failure(reply)
                return
            }
            renaming.browser.chosen = []
            renaming.close()
        })
    }
    function setCase(key: string): void {
        caseStyle = key
        sendSoon()
    }
    function setChange(key: string): void {
        change = key
        sendSoon()
    }
    function setInside(on: bool): void {
        inside = on
        sendSoon()
    }
    function setPerFolder(on: bool): void {
        perFolder = on
        sendSoon()
    }

    function openPiece(index: int, pill: Item): void {
        pieceAt = index
        pieceShown = field.pieces[index]
        pieceMenu.held = pill
        pieceMenu.overChoices = pieceSettings
        pieceMenu.under(pill, [["Remove", () => field.remove(renaming.pieceAt)]], "")
    }
    function setPiece(key: string, value: var): void {
        const entry = Object.assign({}, field.pieces[pieceAt])
        entry[key] = value
        pieceShown = entry
        field.replace(pieceAt, entry)
    }
    function closePiece(): void { pieceMenu.leave() }
    function askFormat(button: Item): void {
        formatMenu.under(button, formats.map(format => [format.name, () => renaming.setPiece("format", format.key),
                                                        renaming.pieceShown.format === format.key ? "current" : ""]), "")
    }
    function insertChoices(): list<var> {
        return groups.map(group => group.map(kind => [["", labels[kind], examples[kind] ?? "", "", []],
                                                      () => field.insert(renaming.freshPiece(kind)), "example"]))
                     .reduce((all, group) => all.length > 0 ? all.concat([null], group) : group, [])
    }
    function insideWords(): string {
        const added = preview.inside ?? null
        if (added === null)
            return inside ? "Counting…" : ""
        return Format.count(added, "item inside", "items inside")
    }
    function summary(): string {
        if (notice !== "")
            return notice
        if (error !== "")
            return "Fix the pattern to see new names"
        if (capped)
            return "Too many items to rename at once"
        if (badCount > 0)
            return Format.count(badCount, "name can’t be used", "names can’t be used")
        if (changedCount === 0)
            return "Nothing changes yet"
        const staying = itemCount - changedCount
        return `${Format.number(changedCount)} will be renamed${staying > 0 ? `, ${Format.number(staying)} stay the same` : ""}`
    }
    function runLabel(): string {
        if (preview.ready !== true || changedCount === 0)
            return "Rename"
        return `Rename ${Format.count(changedCount, "Item", "Items")}`
    }
    function glyphOf(row: var): string {
        return Tokens.fileGlyph(row.kind === "folder" ? "folder" : (row.mime ?? "").split("/")[0])
    }

    onSettledChanged: {
        if (settled && runWhenShown) {
            runWhenShown = false
            run()
        }
    }

    title: `Rename ${Format.number(paths.length)} Items`
    cardWidth: Tokens.explorerRenameWidth
    firstFocus: field

    Component {
        id: pieceSettings
        PieceSettings {
            dialog: renaming
            inset: renaming.pieceMenu.rowInset
        }
    }

    RenameOption {
        width: parent.width
        label: "New name"
        Row {
            width: parent.width
            spacing: Tokens.controlGap
            PiecesField {
                id: field
                width: parent.width - insertButton.width - parent.spacing
                label: "New name"
                pillLabel: entry => renaming.labels[entry.piece] ?? ""
                onEdited: renaming.sendSoon()
                onPillTapped: (index, pill) => renaming.openPiece(index, pill)
                onKeyPressed: event => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
                        renaming.runOnceShown()
                }
            }
            Button {
                id: insertButton
                anchors.verticalCenter: parent.verticalCenter
                filled: true
                glyph: Tokens.glyphDown
                text: "Insert"
                onClicked: renaming.insertMenu.under(insertButton, renaming.insertChoices(), "")
            }
        }
    }
    RenameOption {
        width: parent.width
        Txt {
            width: parent.width
            role: "sub"
            wrapMode: Text.Wrap
            text: "Type around the pieces. Click one to change it."
        }
    }
    RenameOption {
        width: parent.width
        label: "Case"
        Segmented {
            Accessible.name: "Case"
            choices: renaming.cases
            chosen: renaming.caseStyle
            onPicked: key => renaming.setCase(key)
        }
    }
    RenameOption {
        width: parent.width
        label: "Change"
        Segmented {
            Accessible.name: "Change"
            choices: renaming.changes
            chosen: renaming.change
            onPicked: key => renaming.setChange(key)
        }
    }
    RenameOption {
        width: parent.width
        visible: renaming.withFolders
        Row {
            spacing: Tokens.gap
            Switch {
                anchors.verticalCenter: parent.verticalCenter
                Accessible.name: "Also rename what’s inside folders"
                checked: renaming.inside
                onToggled: on => renaming.setInside(on)
            }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                text: "Also rename what’s inside folders"
            }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                role: "sub"
                num: true
                text: renaming.insideWords()
            }
        }
    }
    Hairline { width: parent.width }
    Item {
        width: parent.width
        height: previewHead.implicitHeight
        Txt {
            id: previewHead
            role: "sub"
            text: "New names"
        }
        Txt {
            anchors.right: parent.right
            visible: renaming.numbered
            role: "sub"
            text: "numbered in the window’s order"
        }
    }
    ScrollList {
        id: list
        width: parent.width
        height: Math.min(Tokens.explorerRenamePreview, renaming.height * Tokens.explorerRenameMostOfWindow)
        model: renaming.previewRows.rows
        delegate: RenameRow {
            required property var row
            width: list.width
            glyph: renaming.glyphOf(row)
            where: row.where ?? ""
            before: row.name
            after: row.changed ? row.new_name : row.note ?? "unchanged"
            same: !row.changed
            problem: row.bad ?? ""
            warning: (row.warns ?? []).join(" · ")
        }
    }

    leading: [
        Txt {
            width: parent.width
            height: Tokens.buttonHeight
            role: renaming.troubled ? "danger" : "sub"
            num: true
            elide: Text.ElideRight
            text: renaming.summary()
        }
    ]
    buttons: [
        Button {
            filled: true
            text: "Cancel"
            onClicked: renaming.dismiss()
        },
        Button {
            kind: "primary"
            text: renaming.runLabel()
            enabled: renaming.canRun
            onClicked: renaming.run()
        }
    ]
}
