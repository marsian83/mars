pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: drops

    required property FileBrowser browser
    property list<var> drives: []
    property var trashes: []
    property string packedIn: ""
    property string checked: ""
    property bool checkedTakes: true
    signal trashStarted(string job)

    function driveOf(path: string): string {
        let best = ""
        for (const drive of drives ?? []) {
            const top = drive.path ?? ""
            if (top.length > best.length && Shell.pathWithin(path, top))
                best = top
        }
        return best
    }
    function touchesATrash(path: string): bool {
        return trashes.some(trash => Shell.pathWithin(path, trash.path) || Shell.pathWithin(trash.path, path))
    }
    function pathsOf(drag: var): list<string> {
        return Array.from(drag.urls ?? []).map(url => Shell.localPath(url)).filter(path => path !== "")
    }
    function check(into: string): void {
        if (into === checked || (into === browser.folder && browser.placeKnown) || into === "trash:" || Shell.pathWithin(into, packedIn))
            return
        checked = into
        checkedTakes = true
        Core.call("files.check_name", { folder: into, name: "" }, (ok, reply) => {
            if (ok && drops.checked === into)
                drops.checkedTakes = reply.writable
        })
    }
    function forget(): void { checked = "" }
    function takesFiles(into: string): bool {
        if (Shell.pathWithin(into, packedIn))
            return browser.targetArchiveWritable
        if (into === browser.folder && browser.placeKnown)
            return browser.canChange
        return into !== checked || checkedTakes
    }
    function refuses(action: string, into: string): bool {
        return action === "refused" || (action !== "" && action !== "trash" && !takesFiles(into))
    }
    function actionFor(drag: var, into: string): string {
        const paths = pathsOf(drag)
        const copyOnly = drag.source !== null && drag.supportedActions === Qt.CopyAction
        if (paths.length === 0 || (paths.length === 1 && paths[0] === into))
            return ""
        if (into === "trash:")
            return !copyOnly && !paths.some(path => touchesATrash(path)) ? "trash" : "refused"
        if (paths.some(path => Shell.pathWithin(into, path)))
            return "refused"
        if (Shell.pathWithin(into, packedIn))
            return paths.some(path => Shell.pathWithin(path, packedIn)) ? "refused" : "copy"
        const ours = drag.source !== null
        const action = ours && (copyOnly || drag.proposedAction === Qt.CopyAction) ? "copy"
                     : drag.proposedAction === Qt.MoveAction ? "move"
                     : !ours ? "copy"
                     : paths.every(path => driveOf(path) === driveOf(into)) ? "move" : "copy"
        return action === "move" && paths.every(path => Shell.parentPath(path) === into) ? "" : action
    }
    function drop(drop: var, into: string, window: string): bool {
        const action = actionFor(drop, into)
        const refused = action === "" || refuses(action, into)
        forget()
        if (refused)
            return false
        drop.accept(action === "copy" ? Qt.CopyAction : Qt.MoveAction)
        if (action === "trash")
            browser.run("fileops.trash", { paths: pathsOf(drop), window: window }, started => drops.trashStarted(started.job))
        else
            browser.run(`fileops.${action}`, { sources: pathsOf(drop), into: into, window: window }, null)
        return true
    }
}
