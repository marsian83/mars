pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: menu

    required property FileBrowser browser
    required property ExplorerApp app
    required property string window
    required property DeleteForever asking
    property bool previewOn: false
    readonly property OpenWithApps openWith: app.openWith
    readonly property list<var> templates: app.templates.data.templates ?? []
    readonly property var views: [{ name: "List", view: "list", keys: ["Ctrl", "1"] }, { name: "Grid", view: "grid", keys: ["Ctrl", "2"] },
                                  { name: "Columns", view: "columns", keys: ["Ctrl", "3"] }]
    readonly property bool inTrash: (browser.elsewhere?.topic ?? "").startsWith("trash.items/")
    readonly property var orders: [{ name: "Name", order: "name" }, { name: "Date modified", order: "modified-desc" }, { name: "Size", order: "size-desc" },
                                   { name: "Kind", order: "kind" }]
    signal trashStarted(string job)

    function moreChoices(): list<var> {
        const choices = browser.fileMenu
        const view = browser.view
        const shown = views.filter(entry => entry.view !== "columns" || browser.folder !== "")
                           .map(entry => [browser.menu.keyed(entry.name, entry.keys), () => browser.setView(entry.view), view === entry.view ? "current" : ""])
        const sorts = orders.map(entry => [entry.name, () => browser.setOrder(entry.order), browser.order === entry.order ? "current" : ""])
        return shown.concat([null], sorts, [null, choices.hiddenEntry(),
                            [choices.keyed("Preview pane", "previewPane"), () => previewOn = !previewOn, browser.inColumns ? "disabled" : choices.marked(previewOn)],
                            null, choices.jumpEntry()])
    }

    function open(files: list<var>): void {
        const opened = files.filter(row => row.kind !== "folder").map(row => row.path)
        if (files.length === 1 && browser.opensAsFolder(files[0]))
            browser.goTo(files[0].path)
        else if (opened.length > 0)
            browser.unpacked(opened, paths => browser.run("handlers.open", { paths: paths, order: browser.order }, null))
    }
    function openIn(paths: list<string>, app: string, remember: bool): void {
        browser.unpacked(paths, local => browser.run("handlers.open", { paths: local, app: app, remember: remember }, null))
    }
    function extract(paths: list<string>, into: string): void {
        const jobs = browser.inArchive ? [paths] : paths.map(path => [path])
        for (const sources of jobs)
            browser.run("fileops.extract", { sources: sources, into: into, window: window }, null)
    }
    function compress(paths: list<string>): void {
        browser.run("fileops.compress", { sources: paths, window: window }, null)
    }
    function extractTo(paths: list<string>): void {
        const archive = browser.archive?.path ?? ""
        const start = archive !== "" ? Shell.parentPath(archive) : browser.folder
        Core.call("files.pick", { mode: "folder", app: { id: "com.marslinux.files" }, title: "Extract to", accept: "Extract", folder: start }, (ok, reply) => {
            if (ok && reply.paths.length > 0)
                menu.extract(paths, reply.paths[0])
            else if (!ok && reply.code !== "canceled")
                menu.browser.notice = Format.failure(reply)
        })
    }
    function setDefault(app: string): void {
        browser.run("handlers.set_default", { mime: openWith.answer.mime ?? openWith.askedType, app: app }, () => menu.openWith.defaultSet(app))
    }

    function copy(paths: list<string>): void { offer(paths, false) }
    function copyPaths(paths: list<string>): void {
        const copied = paths.length > 0 ? paths : [browser.folder].filter(folder => folder !== "")
        if (!inTrash && !browser.inArchive && copied.length > 0)
            app.copyPaths(copied)
    }
    function canOpenInNewWindows(files: list<var>): bool {
        return files.length > 0 && files.every(row => browser.opensInNewWindow(row))
    }
    function openInNewWindows(files: list<var>): void {
        if (canOpenInNewWindows(files))
            app.openFolders(files.map(row => row.path))
    }
    function cut(paths: list<string>): void { offer(paths, true) }
    function offer(paths: list<string>, cut: bool): void {
        if (paths.length === 0 || (cut && browser.inArchive))
            return
        const row = paths.length === 1 ? browser.chosenFiles.find(file => file.path === paths[0]) : null
        const image = !cut && row?.image && !browser.inArchive ? row.path : ""
        browser.run("fileops.clip", { paths: paths, cut: cut }, reply => Shell.offerFiles(reply.types, image))
    }
    function canPaste(): bool {
        return browser.canChange && Object.keys(Shell.clipboardFiles()).length > 0
    }
    function paste(into: string): void {
        const offered = Shell.clipboardFiles()
        if (into === "" || Object.keys(offered).length === 0)
            return
        browser.run("fileops.clipped", { types: offered }, clipped => {
            if (clipped.paths.length === 0)
                return
            browser.run(clipped.cut ? "fileops.move" : "fileops.copy", { sources: clipped.paths, into: into, window: window }, started => {
                if (clipped.cut)
                    menu.app.cuts.clearAfter(started.job, offered)
            })
        })
    }
    function removable(paths: list<string>): bool {
        return paths.length > 0 && !browser.elsewhere && (!browser.inArchive || browser.archiveWritable)
    }
    function trash(paths: list<string>): void {
        if (removable(paths))
            browser.run("fileops.trash", { paths: paths, window: window }, started => {
                browser.chosen = []
                menu.trashStarted(started.job)
            })
    }
    function openProperties(paths: list<string>): void {
        if (browser.inArchive)
            return
        const rows = paths.map(path => browser.chosenFiles.find(row => row.path === path) ?? { path: path, kind: path === browser.folder ? "folder" : "" })
        menu.app.openProperties(paths, rows, window)
    }
    function trashed(files: list<var>): list<var> {
        return files.map(row => ({ trash: row.trash, trash_name: row.trash_name, device: row.device, inode: row.inode, born: row.born }))
    }
    function restore(files: list<var>): void {
        if (inTrash && files.length > 0)
            browser.run("fileops.restore", { items: trashed(files), window: window }, () => browser.chosen = [])
    }
    function askToDeleteForever(files: list<var>): void {
        const paths = files.map(row => row.path)
        if (inTrash ? files.length === 0 : !removable(paths))
            return
        const deleted = () => menu.browser.chosen = []
        if (inTrash)
            asking.askToPurge(files.length, files[0].name, () => browser.run("fileops.purge", { items: trashed(files), window: window }, deleted))
        else
            asking.askToSkipTrash(files.length, files[0].name, () => browser.run("fileops.delete", { paths: paths, window: window }, deleted))
    }
    function askToEmpty(): void {
        const count = browser.fileCount
        if (count === 0)
            return
        asking.askToEmptyTrash(count, () => browser.run("fileops.purge", { all: true, window: menu.window }, () => menu.browser.chosen = []))
    }
}
