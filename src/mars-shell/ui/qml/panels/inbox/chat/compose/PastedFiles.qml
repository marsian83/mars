pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: pasted

    readonly property string copiedType: "x-special/gnome-copied-files"
    readonly property string listType: "text/uri-list"
    signal taken(string path)
    signal refused(string why)

    function take(many: bool): bool {
        const offered = Shell.clipboardFiles()
        const copied = offered[copiedType]
        const listed = offered[listType] ?? ""
        if (copied !== undefined || /^file:/m.test(listed)) {
            const types = copied !== undefined ? { [copiedType]: copied } : { [listType]: listed }
            Core.call("fileops.clipped", { types: types }, (ok, answer) => {
                if (!ok)
                    return pasted.refused(`Not attached: ${answer.msg ?? ""}`)
                for (const path of many ? answer.paths : answer.paths.slice(0, 1))
                    pasted.taken(path)
            })
            return true
        }
        const picture = Shell.pastedPicture()
        if (picture === "")
            return false
        taken(picture)
        return true
    }
    function dropped(urls: var): var {
        const paths = Array.from(urls).map(url => Shell.localPath(url)).filter(path => path !== "")
        if (paths.length === 0)
            refused("Not attached: only files on this computer can be dropped here")
        return paths
    }
}
