pragma ComponentBehavior: Bound
import QtQuick

AppWindow {
    id: explorerWindow

    required property int key
    required property ExplorerApp app
    readonly property string token: app.tokenOf(key)
    readonly property string askedFolder: app.asked[key]?.folder ?? ""
    readonly property var crumbs: fileBrowser.placeState.crumbs ?? []
    readonly property var drives: drivesTopic.list
    property Item dropOver: null
    property string dropAction: ""
    property string dropInto: ""
    readonly property bool dropRefused: drops.refuses(dropAction, dropInto)
    property var shownDrive: null
    property string driveNote: ""
    readonly property bool keysTaken: confirmDialog.isOpen || clashQuestion.isOpen || passwordQuestion.isOpen || renameMany.isOpen
                                      || serverConnect.isOpen
                                      || fileBrowser.menu.open
    readonly property bool typing: fileBrowser.Window.activeFocusItem instanceof TextInput

    function shows(folder: string): bool {
        return !fileBrowser.elsewhere && fileBrowser.folder === folder
    }
    function reveal(paths: list<string>): void {
        fileBrowser.showChosen(paths)
        if (!active)
            raise()
    }
    function status(): string {
        const count = fileBrowser.fileCount
        const chosen = fileBrowser.chosenFiles
        const size = chosen.reduce((sum, row) => sum + (row.size ?? 0), 0)
        const base = chosen.length > 0 ? `${Format.number(chosen.length)} of ${Format.number(count)} selected${size > 0 ? ", " + Format.bytes(size) : ""}` : Format.count(count, "item", "items")
        const drive = drops.driveOf(fileBrowser.folder)
        const free = drive !== "" ? explorerWindow.drives.find(row => row.path === drive)?.free ?? null : null
        const line = free !== null && !fileBrowser.elsewhere ? `${base} · ${Format.bytes(free)} free` : base
        return driveNote !== "" ? `${driveNote} · ${line}` : line
    }
    function shownLocation(): string {
        return choices.inTrash ? "trash:" : fileBrowser.folder !== "" ? fileBrowser.folder : fileBrowser.homeFolder
    }
    function noteDrive(): void {
        const top = drops.driveOf(fileBrowser.folder)
        shownDrive = top !== "" ? drives.find(row => row.path === top) ?? null : null
    }
    function leaveGoneDrive(): void {
        const gone = shownDrive !== null && drivesTopic.ready && !drives.some(row => row.mounted && row.path === shownDrive.path)
        if (gone) {
            const name = shownDrive.name
            fileBrowser.goTo(fileBrowser.homeFolder)
            driveNote = `“${name}” was disconnected`
        }
        noteDrive()
    }
    function trashOrPurge(paths: list<string>): void {
        if (choices.inTrash)
            choices.askToDeleteForever(fileBrowser.chosenFiles.filter(row => paths.includes(row.path)))
        else
            choices.trash(paths)
    }
    function hovered(into: string, drag: var, over: Item): void {
        dropOver = over
        dropInto = into
        dropAction = drops.actionFor(drag, into)
        drops.check(into)
    }

    name: token
    title: fileBrowser.elsewhere ? fileBrowser.elsewhere.name : crumbs.length > 0 ? crumbs[crumbs.length - 1].name : "Files"
    implicitWidth: Tokens.explorerWidth
    implicitHeight: Tokens.explorerHeight
    shown: true
    onClosed: explorerWindow.app.closed(key)
    onDrivesChanged: leaveGoneDrive()
    Component.onCompleted: {
        if (askedFolder === "trash:")
            fileBrowser.goElsewhere(trashPlace.place)
    }

    Topic { id: drivesTopic; name: "drives.list/all" }
    JobDetails {
        id: jobDetails
        menu: fileBrowser.menu
        jobs: explorerWindow.app.jobs
    }
    FileDrops {
        id: drops
        browser: fileBrowser
        drives: explorerWindow.drives
        trashes: trashPlace.trashes
        packedIn: fileBrowser.archiveWritable ? fileBrowser.archive.path : ""
        onTrashStarted: job => undoing.follow(job)
    }
    ExplorerMenu {
        id: choices
        browser: fileBrowser
        app: explorerWindow.app
        window: explorerWindow.token
        asking: foreverAsk
        onTrashStarted: job => undoing.follow(job)
    }
    DeleteForever {
        id: foreverAsk
        confirm: confirmDialog
    }

    ExplorerUndo {
        id: undoing
        browser: fileBrowser
        asking: foreverAsk
        window: explorerWindow.token
    }

    FileBrowser {
        id: fileBrowser
        entersArchives: true
        windowToken: explorerWindow.token
        renamesPacked: (path, name, answered) => Core.call("fileops.rename", { path: path, name: name, window: explorerWindow.token }, answered)
        renamesMany: paths => renameMany.ask(paths)
        connects: address => serverConnect.connect(address)
        trashes: paths => explorerWindow.trashOrPurge(paths)
        anchors.fill: parent
        focus: true
        multiple: true
        carries: true
        refusedOver: explorerWindow.dropRefused ? explorerWindow.dropOver : null
        justNowShown: false
        previewShown: choices.previewOn
        folder: explorerWindow.askedFolder === "trash:" ? "" : explorerWindow.askedFolder
        chosen: explorerWindow.app.asked[explorerWindow.key]?.chosen ?? []
        fileVerbs: choices
        onNewWindowAsked: folder => explorerWindow.app.openFolders([folder])
        moreChoices: () => choices.moreChoices()
        arrivals: explorerWindow.app.jobs.destinations
        side.skipped: ["devices"]
        side.tail: [
            ExplorerDrives {
                width: fileBrowser.side.rowWidth
                browser: fileBrowser
                confirm: confirmDialog
                rows: explorerWindow.drives
                onConnectAsked: serverConnect.choose()
            }
        ]
        side.foot: [TrashPlace { id: trashPlace; browser: fileBrowser }]

        function went(): void {
            if (folder !== "")
                Core.send("explorer.went", { folder: folder })
        }
        onFolderChanged: {
            went()
            explorerWindow.driveNote = ""
            explorerWindow.noteDrive()
        }
        Component.onCompleted: went()
        onActivated: path => choices.open(chosenFiles.length > 0 ? chosenFiles : [rowAt(rows.indexOf(rowId(path)))])
        onProgressAsked: (from, job, place) => jobDetails.show(from, job, place)
        onDropHovered: (into, drag, over) => explorerWindow.hovered(into, drag, over)
        onDropLeft: over => {
            if (explorerWindow.dropOver !== over)
                return
            explorerWindow.dropAction = ""
            drops.forget()
        }
        onDroppedOn: (into, drop) => {
            explorerWindow.dropAction = ""
            drops.drop(drop, into, explorerWindow.token)
        }

        Column {
            width: parent.width
            Hairline { width: parent.width }
            Item {
                width: parent.width
                height: Math.max(statusLine.implicitHeight, trashActions.height)
                Footer {
                    id: statusLine
                    width: parent.width - 2 * statusLine.inset - (trashActions.visible ? trashActions.width : 0)
                    anchors.verticalCenter: parent.verticalCenter
                    bottomPadding: Tokens.relatedGap
                    topPadding: Tokens.relatedGap
                    wrapMode: Text.NoWrap
                    elide: Text.ElideRight
                    text: explorerWindow.status()
                }
                Row {
                    id: trashActions
                    visible: choices.inTrash
                    anchors.right: parent.right
                    anchors.rightMargin: statusLine.inset
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: Tokens.controlGap
                    Button {
                        visible: fileBrowser.chosenFiles.length > 0
                        text: "Restore"
                        onClicked: choices.restore(fileBrowser.chosenFiles)
                    }
                    Button {
                        visible: fileBrowser.fileCount > 0
                        text: "Empty Trash…"
                        onClicked: choices.askToEmpty()
                    }
                }
            }
        }
    }

    TextZoomKeys {}

    ConfirmDialog { id: confirmDialog }

    ClashQuestion {
        id: clashQuestion
        window: explorerWindow.token
        app: explorerWindow.app
        browser: fileBrowser
    }

    PasswordQuestion {
        id: passwordQuestion
        window: explorerWindow.token
        app: explorerWindow.app
        browser: fileBrowser
    }

    ServerConnect {
        id: serverConnect
        window: explorerWindow.token
        browser: fileBrowser
    }

    RenameMany {
        id: renameMany
        window: explorerWindow.token
        browser: fileBrowser
    }

    Shortcut { sequence: "Ctrl+N"; enabled: !explorerWindow.keysTaken && !explorerWindow.typing; onActivated: explorerWindow.app.openFolders([explorerWindow.shownLocation()]) }
    Shortcut { sequences: ["Ctrl+Return", "Ctrl+Enter"]; enabled: !explorerWindow.keysTaken && !explorerWindow.typing; onActivated: choices.openInNewWindows(fileBrowser.chosenFiles) }
    Shortcut { sequence: "Ctrl+Shift+C"; enabled: !explorerWindow.keysTaken && !explorerWindow.typing; onActivated: choices.copyPaths(fileBrowser.chosen) }
    Shortcut { sequence: "Ctrl+P"; enabled: !explorerWindow.keysTaken && !fileBrowser.inColumns; onActivated: choices.previewOn = !choices.previewOn }
    Shortcut { sequences: ["Alt+Return", "Alt+Enter"]; enabled: !explorerWindow.keysTaken; onActivated: choices.openProperties(fileBrowser.chosen) }
    Shortcut { sequence: "Ctrl+C"; enabled: !explorerWindow.keysTaken; onActivated: choices.copy(fileBrowser.chosen) }
    Shortcut { sequence: "Ctrl+X"; enabled: !explorerWindow.keysTaken; onActivated: choices.cut(fileBrowser.chosen) }
    Shortcut { sequence: "Ctrl+V"; enabled: !explorerWindow.keysTaken; onActivated: choices.paste(fileBrowser.canChange ? fileBrowser.folder : "") }
    Shortcut { sequence: "Ctrl+K"; enabled: !explorerWindow.keysTaken && !explorerWindow.typing; onActivated: serverConnect.choose() }
    Shortcut { sequence: "Ctrl+Z"; enabled: !explorerWindow.keysTaken; onActivated: undoing.undo() }
    Shortcut { sequence: "Del"; enabled: !explorerWindow.keysTaken; onActivated: fileBrowser.trashChosen() }
    Shortcut { sequence: "Shift+Del"; enabled: !explorerWindow.keysTaken; onActivated: choices.askToDeleteForever(fileBrowser.chosenFiles) }
}
