pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: explorer

    property int nextKey: 0
    readonly property string windowPrefix: `files-${Shell.pid}-`
    readonly property string adoptingWindow: windows.count > 0 ? tokenOf(windows.get(windows.count - 1).key) : ""
    property bool leaving: false
    property int unansweredBeforeQuit: 0
    property var asked: ({})
    property var inspecting: ({})
    readonly property ClipboardCuts cuts: ClipboardCuts {}
    readonly property ExplorerJobs jobs: ExplorerJobs { app: explorer }
    readonly property OpenWithApps openWith: OpenWithApps {}
    readonly property Topic templates: Topic { name: "files.templates/all" }

    function tokenOf(key: int): string {
        return windowPrefix + key
    }
    function windowOpen(token: string): bool {
        for (let i = 0; i < windows.count; ++i) {
            if (tokenOf(windows.get(i).key) === token)
                return true
        }
        return false
    }
    function asksIn(token: string, tagged: string): bool {
        if (tagged === token)
            return true
        return token === adoptingWindow && tagged.startsWith(windowPrefix) && !windowOpen(tagged)
    }
    function openWindow(folder: string, chosen: list<string>): void {
        const key = nextKey++
        asked[key] = { folder: folder, chosen: Array.from(chosen) }
        windows.append({ key: key })
    }
    function openFolders(folders: list<string>): void {
        show({ folders: folders })
    }
    function copyPaths(paths: list<string>): void {
        const text = paths.map(path => Shell.shownPath(path)).join("\n")
        Core.call("clipboard.copy", { text: text }, Core.logged("clipboard.copy"))
    }
    function openProperties(paths: list<string>, rows: list<var>, window: string): void {
        if (paths.length === 0)
            return
        const key = nextKey++
        inspecting[key] = { paths: paths, rows: rows, window: window }
        inspected.append({ key: key })
    }
    function show(request: var): void {
        if (leaving) {
            askBeforeQuit("explorer.show", request)
            return
        }
        const listed = field => (request[field] ?? []).map(path => `${path}`)
        for (const folder of listed("folders"))
            openWindow(folder, [])
        const byFolder = {}
        for (const path of listed("items")) {
            const folder = Shell.parentPath(path)
            byFolder[folder] = (byFolder[folder] ?? []).concat([path])
        }
        for (const folder in byFolder) {
            const open = request.in_open_window ? windowShowing(folder) : null
            if (open)
                open.reveal(byFolder[folder])
            else
                openWindow(folder, byFolder[folder])
        }
        openProperties(listed("properties"), [], "")
    }
    function windowShowing(folder: string): ExplorerWindow {
        for (let i = instantiator.count - 1; i >= 0; --i) {
            const open = instantiator.objectAt(i) as ExplorerWindow
            if (open?.shows(folder))
                return open
        }
        return null
    }
    function indexOfKey(model: ListModel, key: int): int {
        for (let i = 0; i < model.count; ++i) {
            if (model.get(i).key === key)
                return i
        }
        return -1
    }
    function forget(model: ListModel, key: int): void {
        const index = indexOfKey(model, key)
        if (index < 0)
            return
        model.remove(index)
        if (windows.count + inspected.count === 0)
            leave()
    }
    function forgetSoon(model: ListModel, requests: var, key: int): void {
        Qt.callLater(() => {
            delete requests[key]
            explorer.forget(model, key)
        })
    }
    function closed(key: int): void {
        forgetSoon(windows, asked, key)
    }
    function propertiesClosed(key: int): void {
        forgetSoon(inspected, inspecting, key)
    }
    function leave(): void {
        if (leaving)
            return
        leaving = true
        quitAnyway.start()
        askBeforeQuit("explorer.leaving", leftBehind())
    }
    function askBeforeQuit(verb: string, args: var): void {
        ++unansweredBeforeQuit
        Core.call(verb, args, () => {
            if (--explorer.unansweredBeforeQuit === 0)
                Qt.quit()
        })
    }
    function leftBehind(): var {
        const offer = Shell.ownFilesOffer()
        const handed = "types" in offer && !cuts.moving(Shell.clipboardFiles())
        return handed ? { offer: offer } : {}
    }

    Timer {
        id: quitAnyway
        interval: 2000
        onTriggered: Qt.quit()
    }
    ListModel { id: windows }
    ListModel { id: inspected }

    Connections {
        target: Core
        function onConnectedChanged(): void {
            if (Core.connected && !explorer.leaving)
                Core.send("explorer.ready", { windows: explorer.windowPrefix })
        }
    }

    Topic {
        name: "explorer.events"
        onEvent: (name, data) => {
            if (name === "explorer.show")
                explorer.show(data)
            else if (name === "explorer.raise" && instantiator.count > 0)
                (instantiator.objectAt(instantiator.count - 1) as AppWindow).raise()
            else if (name === "explorer.close_all")
                explorer.leave()
        }
    }

    Instantiator {
        id: instantiator
        model: windows
        delegate: ExplorerWindow {
            app: explorer
        }
    }

    Instantiator {
        model: inspected
        delegate: PropertiesWindow {
            app: explorer
        }
    }
}
