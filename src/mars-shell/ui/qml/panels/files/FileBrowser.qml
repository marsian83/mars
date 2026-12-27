pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: fileBrowser

    property string mode: "open"
    property string filter: "all"
    property string folder: ""
    property bool multiple: false
    property var asker: ({})
    property alias chosen: choice.chosen
    readonly property bool ticking: multiple && chosen.length > 1
    property string order: "name"
    property string orderKeptBy: "picker"
    property bool hiddenShown: false
    property bool previewShown: true
    property real columnWidth: Tokens.pickerColumn
    property var elsewhere: null
    property bool justNowShown: true
    property bool carries: false
    property bool escapeClearsChoice: false
    property bool lifts: carries
    property Item refusedOver: null
    property var fileVerbs: null
    property var moreChoices: null
    property var arrivals: []
    property alias side: side
    default property alias footer: footerHolder.data
    readonly property string view: chosenView !== "" ? chosenView : placeState.view ?? "list"
    readonly property bool inColumns: view === "columns" && !searching && folder !== ""
    property var drawnOver: null
    readonly property bool drawing: drawnOver !== null
    readonly property bool hasChoice: drawing ? drawnOver.chosen : chosen.length > 0
    readonly property string opened: drawing ? drawnOver.opened : inColumns && chosen.length === 1 && chosenFiles.length === 1 && opensAsFolder(chosenFiles[0]) ? chosenFiles[0].path : ""
    readonly property string target: opened !== "" ? opened : folder
    readonly property real zoom: TextZoom.factor
    readonly property list<var> chosenFiles: choice.chosenRows
    readonly property FileLook looked: FileLook {
        file: quickLookItem.showing ? quickLookItem.file : fileBrowser.chosenFiles.length === 1 ? fileBrowser.chosenFiles[0] : null
        wanted: quickLookItem.showing || fileBrowser.previewShown || fileBrowser.inColumns
        packed: fileBrowser.inArchive
        measures: fileBrowser.measuresFolders
        whole: quickLookItem.showing
    }
    readonly property ChosenSize chosenSize: ChosenSize { browser: fileBrowser }
    readonly property FileHistory history: FileHistory { browser: fileBrowser }
    readonly property alias jumping: pathJump.shown
    readonly property alias dragPeek: dragPeekItem
    readonly property alias liftedFiles: liftedFilesItem
    readonly property bool pickable: chosen.length > 0 && chosenFiles.length === chosen.length && chosenFiles.every(row => row.matches)
    readonly property bool searching: query !== ""
    readonly property RowModel rows: searching ? settled.rows : elsewhere ? other.rows : folder === "" ? recent.rows : listing.rows
    readonly property int rowCount: rows?.count ?? 0
    property int rowsRevision: 0
    readonly property var lastRow: rowsRevision >= 0 && rowCount > 0 ? rows.get(rowCount - 1) : null
    readonly property int fileCount: lastRow?.id === "" ? rowCount - 1 : rowCount
    readonly property bool stillSearching: lastRow?.walking === true
    readonly property var endNotes: ({
        walking: "Still searching…",
        capped: "This folder has too many files to search them all. Open a smaller folder to search inside it.",
        closest: `Showing the ${Format.number(lastRow?.closest ?? 0)} closest matches`,
        partial: "Some drives were too slow to list",
    })
    readonly property string endNote: fileCount === rowCount ? "" : endNotes[Object.keys(endNotes).find(kind => lastRow?.[kind])] ?? ""
    property var expectedPlace: ({})
    property var crumbs: []
    readonly property bool placeKnown: place.data.path !== undefined
    readonly property var placeState: placeKnown ? place.data : expectedPlace
    readonly property var targetState: opened !== "" ? openedPlace.data : placeState
    readonly property bool targetKnown: opened !== "" ? openedPlace.data.path !== undefined : placeKnown
    readonly property var trail: opened !== "" ? crumbs.concat([{ name: Format.baseName(opened), path: opened }]) : crumbs
    readonly property var sections: places.data.sections ?? []
    readonly property var allPlaces: sections.reduce((all, section) => all.concat(Array.from(section.places)), [])
    readonly property list<string> pinned: sections.filter(section => section.kind === "pinned")
                                                   .reduce((paths, section) => paths.concat(section.places.map(entry => entry.path)), [])
    readonly property var home: allPlaces.find(entry => entry.home === true) ?? null
    readonly property string homeFolder: home?.path ?? "/"
    readonly property string searchRoot: target !== "" ? target : homeFolder
    readonly property string searchTopic: `files.search/${filter}/${Core.segment(searchRoot)}`
    readonly property string searchPlaceName: placeName(searchRoot)
    readonly property string jumpStart: {
        const from = Shell.shownPath(target === "" ? homeFolder : targetArchive ? Shell.parentPath(targetArchive.path) : target)
        return from.endsWith("/") ? from : from + "/"
    }
    readonly property bool canChange: folder !== "" && (inArchive ? archiveWritable : placeState.writable ?? false)
    readonly property bool targetCanChange: target !== "" && (targetArchive ? targetArchiveWritable : targetState.writable ?? false)
    readonly property bool canRename: chosen.length === 1 && !searching && canChange
    readonly property bool canRenameMany: renamesMany !== null && chosen.length > 1 && !inArchive && !elsewhere
                                          && (folder === "" || searching || canChange)
    property bool entersArchives: false
    property bool measuresFolders: false
    readonly property var archive: folder !== "" ? placeState.archive ?? null : null
    readonly property var targetArchive: target !== "" ? targetState.archive ?? null : null
    readonly property bool inArchive: archive !== null
    readonly property bool archiveWritable: inArchive && archive.writable === true && !archive.loading
    readonly property bool targetArchiveWritable: targetArchive !== null && targetArchive.writable === true && !targetArchive.loading
    readonly property bool loading: target !== "" && (!targetKnown || targetState.loading === true || targetArchive?.loading === true)
    readonly property real loadingFraction: targetArchive?.loading ? targetArchive.fraction ?? -1 : -1
    readonly property int targetCount: opened !== "" ? openedListing.rows?.count ?? 0 : fileCount
    readonly property bool rowsReady: searching ? settled.ready : elsewhere ? other.ready : folder === "" ? recent.ready
                                      : listing.ready && (fileCount > 0 || placeKnown && placeState.loading !== true)
    readonly property bool waiting: loading && targetCount === 0 && !searching && pendingRows.shown
    readonly property string failure: {
        const archived = { unreadable: "This archive couldn't be read", encrypted: "This archive is locked",
                           missing: "This archive isn't there any more" }[targetArchive?.error ?? ""]
        const plain = { missing: "This folder isn't there any more", denied: "You can't open this folder",
                        failed: "This folder couldn't be read" }[targetState.error ?? ""]
        return archived ?? plain ?? ""
    }
    readonly property string emptyTone: failure !== "" ? "danger" : "empty"
    readonly property FileMenu fileMenu: fileMenuItem
    readonly property Menu menu: fileMenuItem.menu
    readonly property string emptyText: {
        if (failure !== "")
            return failure
        if (searching)
            return settled.ready && !stillSearching ? `Nothing in “${searchPlaceName}” matches “${query}”` : ""
        if (elsewhere)
            return other.ready ? elsewhere.empty : ""
        if (folder === "")
            return recent.ready ? "No recent files" : ""
        return (opened !== "" ? openedListing.ready : listing.ready) && !loading ? "This folder is empty" : ""
    }
    signal activated(string path)
    signal trashStarted(string job, list<string> paths)
    signal askedToDelete(list<string> paths)
    signal dropHovered(string into, var drag, Item over)
    signal dropLeft(Item over)
    signal droppedOn(string into, var drop)
    signal progressAsked(Item from, string job, string place)
    signal acceptAsked()
    signal newWindowAsked(string folder)

    property string chosenView: ""
    property string query: ""
    property alias cursor: choice.cursor
    readonly property bool roaming: choice.roaming
    property list<string> quickLookSet: []
    property bool tapping: false
    property string renaming: ""
    property string notice: ""
    property var noticeAction: null
    property string revealing: ""
    property var returningTo: null
    property string windowToken: ""
    property var renamesPacked: null
    property var renamesMany: null
    property var connects: null
    readonly property bool canConnect: connects !== null
    property var trashes: paths => fileBrowser.trashPaths(paths)
    readonly property string placesMode: mode === "folder" ? "folder" : mode.startsWith("save") ? "save" : "open"

    function zoomed(size: real): int { return Math.round(size * zoom) }
    function measurable(row: var): string { return measuresFolders && !inArchive && row?.kind === "folder" ? row.path : "" }
    function placeExpected(path: string): var {
        if (openedPlace.data.path === path)
            return openedPlace.data
        const at = crumbs.findIndex(crumb => crumb.path === path)
        if (at >= 0)
            return { crumbs: crumbs.slice(0, at + 1), view: view, writable: canChange, archive: archiveAround(path) }
        const parent = trail.findIndex(crumb => crumb.path === Shell.parentPath(path))
        if (parent >= 0)
            return { crumbs: trail.slice(0, parent + 1).concat([{ name: Format.baseName(path), path: path }]), view: view, writable: canChange, archive: archiveAround(path) }
        return { view: view }
    }
    function archiveAround(path: string): var {
        return inArchive && Shell.pathWithin(path, archive.path) ? archive : null
    }
    function goTo(path: string): void {
        if (path === folder && !elsewhere) {
            if (opened !== "")
                chosen = []
            return
        }
        const keptView = view === "columns" ? view : ""
        history.note()
        returningTo = null
        renameAt("")
        expectedPlace = placeExpected(path)
        elsewhere = null
        folder = path
        chosenView = keptView
        clearSearch()
        choice.clear()
        notice = ""
        focusList()
    }
    function goToFile(into: string, path: string): void {
        goToFiles(into, [path])
    }
    function goToFiles(into: string, paths: list<string>): void {
        if (into !== folder || elsewhere)
            goTo(into)
        showChosen(paths)
    }
    function place(): var {
        return returningTo ?? { place: elsewhere ? elsewhere.topic : target, folder: folder, elsewhere: elsewhere, query: query,
                 view: placeKnown || chosenView !== "" ? view : "", chosen: chosen, opened: opened !== "" ? chosenFiles[0] : null, scroll: content.scrolled() }
    }
    function restore(was: var): void {
        renameAt("")
        if (was.elsewhere)
            goElsewhere(was.elsewhere)
        else
            goTo(was.folder)
        chosenView = was.view
        if (was.query !== query)
            showSearch(was.query)
        if (was.opened)
            showRow(was.opened)
        else
            chooseAgain(was.chosen)
        focusList()
        returningTo = was
        finishReturn()
    }
    function chooseAgain(paths: list<string>): void {
        if (paths.length > 0)
            showChosen(paths)
        else
            chosen = []
    }
    function finishReturn(): void {
        if (returningTo === null || !rowsReady || loading || stillSearching)
            return
        const was = returningTo
        returningTo = null
        choice.letGoUnlisted()
        if (was.query === "")
            Qt.callLater(content.scrollTo, was.scroll)
    }
    function letGo(paths: list<string>): void { history.unrecorded(() => choice.letGo(paths)) }
    function showChosen(paths: list<string>): void {
        returningTo = null
        clearSearch()
        focusList()
        revealing = paths[0]
        chosen = paths
        revealListed()
    }
    function showRow(row: var): void {
        chooseFile(row)
        revealing = row.path
        revealListed()
    }
    function revealListed(): void {
        if (!choice.wants(revealing)) {
            revealing = ""
            return
        }
        const index = rows?.indexOf(rowId(revealing)) ?? -1
        if (index < 0 || index >= fileCount)
            return
        revealing = ""
        content.reveal(index)
    }
    function goElsewhere(place: var): void {
        history.note()
        returningTo = null
        renameAt("")
        expectedPlace = ({})
        crumbs = []
        elsewhere = place
        folder = ""
        chosenView = ""
        clearSearch()
        choice.clear()
        notice = ""
        focusList()
    }
    function focusList(): void { content.forceActiveFocus() }
    function placeName(path: string): string {
        return allPlaces.find(entry => entry.path === path)?.name ?? (Format.baseName(path) || path)
    }
    function connect(address: string): void {
        if (connects)
            connects(address)
    }
    function jump(startText: string): void { pathJump.show(startText) }
    function jumpFromHere(): void { pathJump.showHere() }
    function goUp(): void {
        if (trail.length > 1)
            goTo(trail[trail.length - 2].path)
    }
    function setView(next: string): void {
        returningTo = null
        chosenView = next
        if (folder !== "")
            Core.send("files.view", { path: folder, view: next })
        focusList()
    }
    function setOrder(next: string): void {
        returningTo = null
        order = next
        Core.send("files.order", { by: orderKeptBy, order: next })
        focusList()
    }
    function showHidden(shown: bool): void {
        hiddenShown = shown
        Core.send("files.hidden", { shown: shown })
    }
    function search(text: string): void {
        returningTo = null
        if (text !== "" && opened !== "") {
            const into = opened
            expectedPlace = placeExpected(into)
            chosenView = view
            folder = into
            choice.clear()
        }
        query = text
    }
    function showSearch(text: string): void {
        pathBar.showSearch(text)
        query = text
    }
    function jumpToSearch(): void { pathBar.focusSearch() }
    function clearSearch(): void {
        query = ""
        pathBar.clearSearch()
    }

    function rowAt(index: int): var { return index >= 0 && index < fileCount ? rows.get(index) : null }
    function rowId(path: string): string { return choice.idOf(path) }
    function beside(row: var): list<var> {
        const at = row?.path ? rows?.indexOf(rowId(row.path)) ?? -1 : -1
        return at < 0 ? [] : [rowAt(at - 1), rowAt(at + 1)].filter(near => near !== null)
    }
    function isChosen(path: string): bool { return chosen.length > 0 && choice.has(path) }
    function byTap(change: var): void {
        const before = tapping
        returningTo = null
        tapping = true
        try {
            change()
        } finally {
            tapping = before
        }
    }
    function clearChosen(): void {
        returningTo = null
        chosen = []
    }
    function choose(index: int, modifiers: int): void { byTap(() => choice.choose(index, modifiers)) }
    function chooseFile(row: var): void {
        returningTo = null
        choice.chooseRow(row)
    }
    function armBox(item: Item, at: point): void { content.armBox(item, at) }
    function beginBox(into: string, modifiers: int): void {
        if (into !== folder)
            goTo(into)
        returningTo = null
        focusList()
        drawnOver = { opened: opened, chosen: chosen.length > 0 }
        choice.beginBox(modifiers)
    }
    function stretchBox(cells: rect, across: int, rightward: bool, downward: bool): void {
        byTap(() => choice.stretchBox(cells, across, rightward, downward))
    }
    function endBox(): void {
        choice.endBox()
        drawnOver = null
    }
    function cancelBox(): void {
        content.letGoBox()
        choice.cancelBox()
        drawnOver = null
    }
    function toggle(index: int): void { byTap(() => choice.toggle(index)) }
    function chooseAll(): void {
        returningTo = null
        choice.chooseAll()
    }
    function opensAsFolder(row: var): bool { return row.kind === "folder" || (entersArchives && row.browsable === true) }
    function opensInNewWindow(row: var): bool { return row.kind === "folder" && !inArchive && !elsewhere }
    function open(index: int): void {
        const row = rowAt(index)
        if (!row)
            return
        if (opensAsFolder(row))
            goTo(row.path)
        else if (row.matches)
            activated(row.path)
    }
    function step(by: int, modifiers: int): void {
        returningTo = null
        const next = choice.step(by, modifiers)
        if (next >= 0)
            content.reveal(next)
    }
    function chosenByStep(): bool { return choice.madeByStep() }
    function roam(by: int): void {
        returningTo = null
        const next = choice.roam(by)
        if (next >= 0)
            content.reveal(next)
    }
    function toggleCursor(): void {
        returningTo = null
        choice.toggleCursor()
    }
    function showMenu(index: int, file: var, at: Item, x: real, y: real): void {
        if (file && !isChosen(file.path))
            choose(index, Qt.NoModifier)
        menu.popup(at, x, y, fileMenu.choicesFor(file), "")
    }
    function menuAtCursor(): void {
        const index = rowAt(cursor) ? cursor : chosen.length > 0 ? rows?.indexOf(rowId(chosen[0])) ?? -1 : -1
        const file = rowAt(index)
        if (file)
            content.reveal(index)
        const at = file ? content.itemAt(index) : content
        showMenu(index, file, at, at.width / 2, at === content ? Tokens.pad : at.height)
    }
    function openSearchHit(): void {
        if (!searching || !found.ready)
            return
        const hit = rowAt(cursor)
        if (hit && isChosen(hit.path)) {
            open(cursor)
        } else if (fileCount > 0) {
            choose(0, Qt.NoModifier)
            content.reveal(0)
            focusList()
        }
    }
    function typeAhead(letter: string): void {
        returningTo = null
        const found = choice.typeAhead(letter)
        if (found >= 0)
            content.reveal(found)
    }

    function nameProblem(problem: string): string {
        return ({ empty: "Type a name", slash: "A name can't have a / in it", dot: "A name can't be . or ..",
                  too_long: "That name is too long" })[problem] ?? ""
    }
    function cantSaveIn(path: string): string { return `You can't save in “${placeName(path)}”. Choose another folder.` }
    function run(verb: string, args: var, then: var): void {
        notice = ""
        Core.call(verb, args, (ok, reply) => {
            if (!ok) {
                fileBrowser.notice = reply.msg ?? reply.code ?? ""
                return
            }
            if (then)
                then(reply)
        })
    }
    function unpacked(paths: list<string>, then: var): void {
        if (!inArchive) {
            then(paths)
            return
        }
        const out = []
        for (const path of paths)
            run("files.unpack", { path: path }, reply => {
                out.push(reply.path)
                if (out.length === paths.length)
                    then(out)
            })
    }
    function newFolder(): void {
        makeHere("fileops.new_folder", {})
    }
    function newFile(template: string): void {
        makeHere("fileops.new_file", template !== "" ? { template: template } : {})
    }
    function makeHere(verb: string, args: var): void {
        if (!targetCanChange)
            return
        if (opened !== "")
            goTo(opened)
        run(verb, Object.assign({ folder: folder, window: windowToken }, args), reply => {
            fileBrowser.showChosen([reply.path])
            fileBrowser.renameAt(reply.path)
        })
    }
    function startRename(): void {
        if (canRenameMany)
            renamesMany(inWindowOrder(chosen))
        else if (canRename)
            renameAt(chosen[0])
    }
    function inWindowOrder(paths: list<string>): list<string> {
        const places = new Map(paths.map(path => [path, rows?.indexOf(rowId(path)) ?? -1]))
        return Array.from(paths).sort((first, second) => places.get(first) - places.get(second))
    }
    function renameAt(path: string): void {
        renameEdit.save(true)
        if (!renameEdit.editing)
            renaming = path
    }
    function renameIn(item: FileItem): void {
        renameEdit.slot = item.nameSlot
        renameEdit.textAlign = item.nameAlign
        renameEdit.textSize = item.nameSize
        if (renameEdit.editing)
            return
        renameEdit.begin(item.file.name)
        if (item.file.kind === "folder")
            renameEdit.field.selectAll()
        else
            renameEdit.field.selectStem()
    }
    function rename(path: string, name: string): var {
        const packed = inArchive
        const answered = (ok, reply) => {
            if (ok && !packed)
                fileBrowser.history.unrecorded(() => choice.replace(path, reply.path))
            renameEdit.resolve(ok ? "" : reply.msg ?? reply.code ?? "")
        }
        notice = ""
        if (packed)
            renamesPacked(path, name, answered)
        else
            Core.call("files.rename", { path: path, name: name }, answered)
        return null
    }
    function trashChosen(): void {
        if (chosen.length === 0 || (inArchive && !archiveWritable))
            return
        trashes(chosen)
    }
    function trashPaths(paths: list<string>): void {
        run("fileops.trash", { paths: paths, window: windowToken }, started => {
            fileBrowser.letGo(paths)
            fileBrowser.trashStarted(started.job, paths)
        })
    }
    function quickLook(): void {
        const file = chosenFiles.find(row => row.kind !== "folder")
        if (!file)
            return
        quickLookSet = chosenFiles.length > 1 ? chosenFiles.map(row => row.path) : []
        quickLookItem.show(file, content.itemAt(rows.indexOf(rowId(file.path))))
    }
    function quickLookKey(event: KeyEvent): void {
        if (quickLookItem.zoomedByKey(event) || event.modifiers !== Qt.NoModifier)
            return
        const sideways = { [Qt.Key_Left]: -1, [Qt.Key_Right]: 1 }[event.key] ?? 0
        if (sideways !== 0 && quickLookSet.length > 1) {
            quickLookCycle(sideways)
            return
        }
        if (sideways !== 0) {
            step(sideways, Qt.NoModifier)
            return
        }
        if (event.key !== Qt.Key_Up && event.key !== Qt.Key_Down)
            return
        quickLookSet = []
        content.moves(event)
    }
    function quickLookCycle(by: int): void {
        const count = quickLookSet.length
        const at = quickLookSet.indexOf(quickLookItem.file.path)
        const row = chosenFiles.find(candidate => candidate.path === quickLookSet[(at + by + count) % count])
        if (row)
            quickLookItem.swap(row)
    }
    function quickLookFollowsChoice(): void {
        const row = chosenFiles[0]
        if (quickLookItem.isOpen && quickLookSet.length === 0 && row && row.path !== quickLookItem.file.path)
            quickLookItem.swap(row)
    }
    function pin(path: string): void { run("files.pin", { path: path }, null) }
    function unpin(path: string): void { run("files.unpin", { path: path }, null) }

    onNoticeChanged: noticeAction = null
    onRowsChanged: if (drawing) cancelBox()
    onRowsReadyChanged: Qt.callLater(finishReturn)
    onLoadingChanged: Qt.callLater(finishReturn)
    onStillSearchingChanged: Qt.callLater(finishReturn)
    onPlaceStateChanged: {
        const known = placeState.crumbs ?? crumbs
        if (JSON.stringify(known) !== JSON.stringify(crumbs))
            crumbs = known
    }
    onChosenFilesChanged: {
        quickLookFollowsChoice()
        if (revealing !== "")
            revealListed()
    }
    onFileCountChanged: {
        if (revealing !== "")
            revealListed()
    }

    Keys.onPressed: event => event.accepted = fileKeys.anywhere(event)

    InlineEdit {
        id: renameEdit
        textAlign: 0
        commit: name => fileBrowser.rename(fileBrowser.renaming, name)
        onFailed: why => fileBrowser.notice = why
        onDone: fileBrowser.renaming = ""
    }

    Topic { id: places; name: `files.places/${fileBrowser.placesMode}` }
    Topic { id: place; name: fileBrowser.folder !== "" ? `files.place/${Core.segment(fileBrowser.folder)}` : "" }
    Topic { id: openedPlace; name: fileBrowser.opened !== "" ? `files.place/${Core.segment(fileBrowser.opened)}` : "" }
    Topic { id: openedListing; name: fileBrowser.opened !== "" ? fileBrowser.folderTopic(fileBrowser.opened) : "" }
    Topic { id: listing; name: fileBrowser.folder !== "" && !fileBrowser.searching ? fileBrowser.folderTopic(fileBrowser.folder) : "" }
    Topic { id: recent; name: fileBrowser.folder === "" && !fileBrowser.elsewhere && !fileBrowser.searching ? `files.recent/${fileBrowser.filter}` : "" }
    Topic { id: other; name: fileBrowser.elsewhere && !fileBrowser.searching ? fileBrowser.elsewhere.topic : "" }
    Topic {
        id: found
        name: fileBrowser.query !== "" ? `${fileBrowser.searchTopic}/${Core.segment(fileBrowser.query)}`
              : pathBar.searchFocused ? fileBrowser.searchTopic : ""
        onChanged: {
            if (found.ready || fileBrowser.query === "")
                settled.name = found.name
        }
    }
    Topic { id: settled }
    Connections {
        target: fileBrowser.rows
        function onModelReset() { fileBrowser.rowsRevision++ }
        function onDataChanged() { fileBrowser.rowsRevision++ }
    }

    function folderTopic(path: string): string {
        return `files.folder/${order}/${hiddenShown ? "shown" : "hidden"}/${filter}/${Core.segment(path)}`
    }

    Pending { id: pendingRows; active: fileBrowser.loading && fileBrowser.targetCount === 0 }

    RowChoice {
        id: choice
        rows: fileBrowser.rows
        count: fileBrowser.fileCount
        multiple: fileBrowser.multiple
        holding: !fileBrowser.rowsReady
        keyedByPath: fileBrowser.folder === "" || fileBrowser.searching
        typeAheadMs: Tokens.pickerTypeAheadMs
    }

    FileKeys { id: fileKeys; browser: fileBrowser }
    DragPeek { id: dragPeekItem; browser: fileBrowser }
    LiftedFiles { id: liftedFilesItem; browser: fileBrowser }

    Row {
        anchors.fill: parent

        PlacesSide {
            id: side
            browser: fileBrowser
            sections: fileBrowser.sections
            width: sideEdge.paneWidth
            height: parent.height
        }
        Hairline { vertical: true; height: parent.height }

        Column {
            id: main
            width: fileBrowser.width - side.width - 1
            height: parent.height

            PathBar {
                id: pathBar
                browser: fileBrowser
                width: main.width
                onSearched: text => fileBrowser.search(text)
            }
            BrowserBody {
                id: content
                browser: fileBrowser
                keys: fileKeys
                width: main.width
                height: main.height - pathBar.height - noticeLine.height - footerHolder.height
                focus: true
            }
            Item {
                id: noticeLine
                visible: fileBrowser.notice !== ""
                width: main.width
                height: visible ? Math.max(noticeText.height, noticeButton.visible ? noticeButton.y + noticeButton.height : 0) : 0
                Footer {
                    id: noticeText
                    width: Math.min(main.width - 2 * inset - (noticeButton.visible ? noticeButton.width + Tokens.controlGap : 0), Tokens.readWidth)
                    tone: "danger"
                    text: fileBrowser.notice
                }
                Button {
                    id: noticeButton
                    visible: fileBrowser.noticeAction !== null
                    x: noticeText.x + noticeText.contentWidth + Tokens.controlGap
                    y: noticeText.topPadding + (noticeText.contentHeight - height) / 2
                    kind: "link"
                    text: fileBrowser.noticeAction?.text ?? ""
                    onClicked: fileBrowser.noticeAction?.run(noticeButton)
                }
            }
            Item {
                id: footerHolder
                width: main.width
                height: childrenRect.height
            }
        }
    }

    PaneEdge {
        id: sideEdge
        name: "files.side"
        standard: Tokens.pickerSide
        least: Tokens.pickerSideLeast
        most: Tokens.pickerSideMost
        room: fileBrowser.width - Tokens.pickerListLeast
        x: side.width - width / 2
        height: parent.height
    }
    Item {
        anchors.fill: parent
        TapHandler {
            acceptedButtons: Qt.BackButton | Qt.ForwardButton
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: (point, button) => fileBrowser.history.go(button === Qt.BackButton ? -1 : 1)
        }
    }
    PathJump { id: pathJump; browser: fileBrowser; anchors.fill: parent }
    FileMenu { id: fileMenuItem; browser: fileBrowser }
    QuickLook {
        id: quickLookItem
        looked: fileBrowser.looked
        nearby: fileBrowser.beside(quickLookItem.file)
        onKeyPressed: event => fileBrowser.quickLookKey(event)
    }
}
