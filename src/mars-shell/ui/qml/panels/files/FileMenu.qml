pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: fileMenu

    required property FileBrowser browser
    readonly property Menu menu: menuItem
    readonly property var verbs: browser.fileVerbs
    readonly property bool picking: verbs === null
    readonly property bool inTrash: !picking && verbs.inTrash
    readonly property bool away: !picking && !inTrash && Boolean(browser.elsewhere)
    readonly property bool browsing: !picking && !inTrash && !away
    readonly property bool packed: browser.inArchive
    readonly property bool editing: !packed || browser.archiveWritable
    readonly property var keys: ({
        goIn: ["Ctrl", "↓"], enter: ["Enter"], newWindow: ["Ctrl", "Enter"], preview: ["Space"],
        cut: ["Ctrl", "X"], copy: ["Ctrl", "C"], copyPath: ["Ctrl", "Shift", "C"], paste: ["Ctrl", "V"],
        rename: ["F2"], newFolder: ["Ctrl", "Shift", "N"], trash: ["Delete"], deleteForever: ["Shift", "Delete"],
        properties: ["Alt", "Enter"], hidden: ["Ctrl", "Shift", "."], previewPane: ["Ctrl", "P"], jump: ["Ctrl", "L"]
    })

    function keyed(label: string, key: string): var { return menuItem.keyed(label, keys[key]) }
    function allowed(can: bool): string { return can ? "" : "disabled" }
    function marked(on: bool): string { return on ? "checked" : "unchecked" }
    function pathsOf(files: list<var>): list<string> { return files.map(row => row.path) }
    function lined(groups: list<var>): list<var> {
        return groups.filter(group => group.length > 0).reduce((all, group) => all.length > 0 ? all.concat([null], group) : group, [])
    }

    function choicesFor(file: var): list<var> {
        if (!file)
            return lined(placeGroups())
        const files = browser.chosenFiles.length > 0 ? browser.chosenFiles : [file]
        return lined([opening(file, files), unpacking(files), clipping(file, files), changing(file, files), removing(files), describing(files)])
    }
    function placeGroups(): list<var> {
        if (picking)
            return [browser.targetCanChange ? [newFolderEntry()] : []]
        if (inTrash)
            return [[["Empty Trash…", () => verbs.askToEmpty(), allowed(browser.fileCount > 0)]]]
        if (away)
            return []
        if (browser.targetArchive)
            return [[["Extract all to…", () => verbs.extractTo([browser.targetArchive.path])]],
                    browser.targetArchiveWritable ? [newFolderEntry(), pasteEntry(browser.target)] : [],
                    [hiddenEntry()]]
        return [[newFolderEntry(), newFileEntry(), pasteEntry(browser.target), copyPathEntry([])],
                browser.target !== "" && !browser.searching ? [terminalEntry(browser.target)] : [],
                [hiddenEntry(), propertiesEntry([browser.target])]]
    }

    function opening(file: var, files: list<var>): list<var> {
        if (picking)
            return choosing(file)
        if (inTrash)
            return [["Restore", () => verbs.restore(files)]].concat(files.length === 1 ? previewing(file) : [])
        if (away)
            return previewing(file)
        const out = [[keyed("Open", "enter"), () => verbs.open(files)]]
        if (verbs.canOpenInNewWindows(files))
            out.push([keyed("Open in New Window", "newWindow"), () => verbs.openInNewWindows(files)])
        if (files.length === 1 && file.kind !== "folder")
            out.push(openWithEntry(file))
        if (files.length === 1 && file.kind === "folder" && !packed)
            out.push(terminalEntry(file.path))
        if (files.length === 1 && !packed && (browser.searching || browser.folder === "") && Shell.pathWithin(file.path, "/"))
            out.push(["Show in Folder", () => browser.goToFile(Shell.parentPath(file.path), file.path)])
        return out
    }
    function choosing(file: var): list<var> {
        const folder = file.kind === "folder"
        const out = []
        if (folder)
            out.push([keyed("Open", "goIn"), () => browser.goTo(file.path)])
        else if (file.matches)
            out.push([keyed(browser.placesMode === "save" ? "Replace this file" : "Choose", "enter"), () => browser.activated(file.path)])
        if (folder && browser.mode === "folder")
            return out.concat([[`Choose “${file.name}”`, () => browser.activated(file.path)]])
        return out.concat(previewing(file))
    }
    function previewing(file: var): list<var> {
        return file.kind !== "folder" ? [[keyed("Preview", "preview"), () => browser.quickLook()]] : []
    }
    function unpacking(files: list<var>): list<var> {
        if (!browsing || packed || !files.every(row => row.browsable === true))
            return []
        const paths = pathsOf(files)
        return [["Extract here", () => verbs.extract(paths, browser.folder), allowed(browser.canChange)],
                ["Extract to…", () => verbs.extractTo(paths)]]
    }
    function clipping(file: var, files: list<var>): list<var> {
        if (!browsing)
            return []
        const paths = pathsOf(files)
        const copying = [keyed("Copy", "copy"), () => verbs.copy(paths)]
        if (packed)
            return [copying, ["Extract to…", () => verbs.extractTo(paths)]]
        const into = file.kind === "folder" && paths.length === 1 ? file.path : browser.folder
        return [[keyed("Cut", "cut"), () => verbs.cut(paths), leaving()], copying, copyPathEntry(paths), pasteEntry(into)]
    }
    function changing(file: var, files: list<var>): list<var> {
        if (picking)
            return [renameEntry()].concat(pinning(file, files), browser.canChange ? [newFolderEntry()] : [])
        if (!browsing)
            return []
        const pin = packed ? [] : pinning(file, files)
        return editing ? [renameEntry()].concat(compressing(files), pin, [[keyed("Move to Trash", "trash"), () => verbs.trash(pathsOf(files)), leaving()]]) : pin
    }
    function compressing(files: list<var>): list<var> {
        if (packed || browser.searching || browser.folder === "")
            return []
        const label = files.length === 1 ? `Compress “${files[0].name}”` : `Compress ${Format.number(files.length)} Items`
        return [[label, () => verbs.compress(pathsOf(files)), allowed(browser.canChange)]]
    }
    function pinning(file: var, files: list<var>): list<var> {
        return files.length === 1 && file.kind === "folder" ? [pinEntry(file.path)] : []
    }
    function crumbChoices(path: string): list<var> {
        if (path === "" || browser.targetArchive && path.startsWith(browser.targetArchive.path))
            return []
        if (!browsing)
            return picking ? [pinEntry(path)] : []
        return lined([[[keyed("Open in New Window", "newWindow"), () => browser.newWindowAsked(path)], copyPathEntry([path])],
                      [pinEntry(path)],
                      [propertiesEntry([path])]])
    }
    function removing(files: list<var>): list<var> {
        if (picking)
            return [[keyed("Move to Trash", "trash"), () => browser.trashChosen()],
                    deleteForeverEntry(() => browser.askedToDelete(browser.chosen))]
        if (inTrash)
            return [deleteForeverEntry(() => verbs.askToDeleteForever(files))]
        return []
    }
    function describing(files: list<var>): list<var> {
        return inTrash || (browsing && !packed) ? [propertiesEntry(pathsOf(files))] : []
    }
    function leaving(): string {
        return allowed(browser.folder === "" || browser.searching || browser.canChange)
    }

    function newFolderEntry(): var { return [keyed("New folder", "newFolder"), () => browser.newFolder(), allowed(browser.targetCanChange)] }
    function newFileEntry(): var {
        if (verbs.templates.length === 0)
            return ["New text file", () => browser.newFile(""), allowed(browser.targetCanChange)]
        return ["New file", ["New file", () => [["Text file", () => browser.newFile("")], null]
                                                .concat(verbs.templates.map(template => [template.name, () => browser.newFile(template.path)]))],
                allowed(browser.targetCanChange)]
    }
    function renameEntry(): var {
        const count = browser.chosen.length
        if (count > 1 && browser.renamesMany !== null)
            return [keyed(`Rename ${Format.number(count)} Items…`, "rename"), () => browser.startRename(), allowed(browser.canRenameMany)]
        return [keyed("Rename", "rename"), () => browser.startRename(), allowed(browser.canRename)]
    }
    function pasteEntry(into: string): var { return [keyed("Paste", "paste"), () => verbs.paste(into), allowed(verbs.canPaste())] }
    function copyPathEntry(paths: list<string>): var {
        return [keyed("Copy Path", "copyPath"), () => verbs.copyPaths(paths), allowed(paths.length > 0 || browser.folder !== "")]
    }
    function deleteForeverEntry(ask: var): var { return [keyed("Delete Forever…", "deleteForever"), ask, "danger"] }
    function propertiesEntry(paths: list<string>): var { return [keyed("Properties", "properties"), () => verbs.openProperties(paths)] }
    function terminalEntry(folder: string): var { return ["Open in Terminal", () => verbs.openTerminal(folder)] }
    function hiddenEntry(): var {
        return [keyed("Show hidden files", "hidden"), () => browser.showHidden(!browser.hiddenShown), marked(browser.hiddenShown)]
    }
    function jumpEntry(): var { return [keyed("Go to Path…", "jump"), () => browser.jumpFromHere()] }
    function pinEntry(path: string): var {
        return browser.pinned.indexOf(path) >= 0 ? ["Unpin from the sidebar", () => browser.unpin(path)]
                                                 : ["Pin to the sidebar", () => browser.pin(path)]
    }

    function openWithEntry(file: var): var {
        verbs.openWith.ask(file.mime)
        return ["Open with", ["Open with", () => openWithChoices(file)]]
    }
    function openWithChoices(file: var): list<var> {
        const apps = verbs.openWith
        const offered = apps.offered()
        const opener = entry => [["", entry.name, apps.isDefault(entry) ? "Default" : "", "", []], () => verbs.openIn([file.path], entry.id, false)]
        const others = () => apps.othersThan(offered)
        const defaults = () => offered.concat(others()).map(entry => [entry.name, () => verbs.setDefault(entry.id), apps.isDefault(entry) ? "current" : ""])
        return offered.map(opener).concat([null,
                                           ["Other app…", ["Other app", () => others().map(entry => [entry.name, () => verbs.openIn([file.path], entry.id, true)])]],
                                           ["Set as default…", ["Always open with", defaults]]])
    }

    Menu { id: menuItem }
}
