pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: viewer

    property int nextKey: 0
    property var asked: ({})
    property bool leaving: false
    property bool announced: false
    readonly property bool filesOpen: explorer.data.running ?? false

    function folderOf(path: string): string {
        return Shell.parentPath(path)
    }
    function windowFor(folder: string): ViewerWindow {
        for (let at = 0; at < instantiator.count; ++at) {
            const window = instantiator.objectAt(at) as ViewerWindow
            if (window && window.folder === folder)
                return window
        }
        return null
    }
    function show(request: var): void {
        const order = request.order ?? ""
        for (const path of request.paths ?? []) {
            const open = windowFor(folderOf(path))
            if (open) {
                open.showPath(path, order)
                continue
            }
            const key = nextKey++
            asked[key] = { path: path, order: order }
            windows.append({ key: key })
        }
    }
    function closed(key: int): void {
        Qt.callLater(() => {
            delete viewer.asked[key]
            for (let at = 0; at < windows.count; ++at) {
                if (windows.get(at).key === key) {
                    windows.remove(at)
                    break
                }
            }
            viewer.leaveIfIdle()
        })
    }
    function leaveIfIdle(): void {
        if (!announced || leaving || windows.count > 0 || filesOpen || !explorer.ready)
            return
        leaving = true
        quitAnyway.start()
        Core.call("viewer.leaving", {}, () => Qt.quit())
    }

    onFilesOpenChanged: leaveIfIdle()

    Timer {
        id: quitAnyway
        interval: 2000
        onTriggered: Qt.quit()
    }
    ListModel { id: windows }
    Topic { id: explorer; name: "explorer"; onChanged: viewer.leaveIfIdle() }

    Connections {
        target: Core
        function onConnectedChanged(): void {
            if (Core.connected && !viewer.leaving)
                Core.call("viewer.ready", {}, () => {
                    viewer.announced = true
                    viewer.leaveIfIdle()
                })
        }
    }
    Topic {
        name: "viewer.events"
        onEvent: (name, data) => {
            if (name === "viewer.show")
                viewer.show(data)
            else if (name === "viewer.close_all")
                for (let at = 0; at < instantiator.count; ++at)
                    (instantiator.objectAt(at) as ViewerWindow).leave()
        }
    }
    Instantiator {
        id: instantiator
        model: windows
        delegate: ViewerWindow {
            app: viewer
        }
    }
}
