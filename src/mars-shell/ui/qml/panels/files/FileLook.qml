pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: fileLook

    property var file: null
    property bool wanted: false
    property bool packed: false
    property bool measures: false
    readonly property string path: wanted ? file?.path ?? "" : ""
    readonly property FolderSize folderSize: FolderSize { folder: fileLook.measures && !fileLook.packed && fileLook.file?.kind === "folder" ? fileLook.path : "" }
    property string reached: ""
    property var details: null
    property var shown: null
    property var shownDetails: null
    readonly property bool settled: path !== "" && shown?.path === path
    property string source: ""
    property bool whole: false
    property string peek: ""
    property bool peekWhole: false
    property bool peekMore: false
    property bool markdown: false
    property string page: ""
    property bool peeking: false
    readonly property string kind: shownDetails?.kind ?? shown?.kind ?? ""
    readonly property bool plays: source !== "" && (kind === "video" || kind === "audio")
    readonly property var photo: details?.photo ?? null
    readonly property string dimensions: details?.width ? `${details.width} × ${details.height}` : ""
    readonly property Pending late: Pending {
        id: late
        active: fileLook.path !== "" && !fileLook.settled
        onShownChanged: if (late.shown) fileLook.settle()
    }

    function pictured(row: var): var {
        if (shown === null || row?.path !== shown.path)
            return row
        const drawn = source !== "" && source !== shown.path ? { path: source } : {}
        if (page !== "")
            drawn.thumb = page
        if (shownDetails?.animated)
            drawn.animated = true
        return Object.keys(drawn).length > 0 ? Object.assign({}, row, drawn) : row
    }
    function unpackable(row: var): bool {
        return row.image === true || row.textual === true || row.kind === "pdf"
    }
    function drawsItself(row: var): bool {
        return row.image === true || (row.thumb ?? "") !== "" || ["folder", "video", "audio"].includes(row.kind)
    }
    function clearContents(): void {
        source = ""
        shownDetails = null
        peek = ""
        peekWhole = false
        peekMore = false
        markdown = false
        page = ""
    }
    function settle(): void {
        if (!settled) {
            clearContents()
            shown = file
        }
        source = reached
        if (details !== null)
            shownDetails = details
    }
    function readPeek(asked: string, from: string): void {
        if (peeking)
            return
        peeking = true
        askPeek(asked, from)
    }
    function askPeek(asked: string, from: string): void {
        const wholeAsked = whole
        Core.call("files.peek", { path: from, whole: wholeAsked }, (ok, reply) => {
            if (fileLook.path !== asked)
                return
            fileLook.settle()
            if (!ok || (fileLook.peekWhole && !wholeAsked))
                return
            fileLook.markdown = reply.markdown
            fileLook.peek = reply.text
            fileLook.peekMore = reply.more
            fileLook.peekWhole = wholeAsked
        })
    }
    function openLink(link: string): void {
        const folder = source.slice(0, source.lastIndexOf("/") + 1)
        const target = /^[a-z][a-z0-9+.-]*:/i.test(link) ? link : Shell.fileUrl(folder) + link
        Launch.call("spawn.open", { uri: target }, Core.logged("files: open a link"))
    }
    function readPage(asked: string, from: string): void {
        Core.call("files.page", { path: from }, (ok, reply) => {
            if (fileLook.path !== asked)
                return
            fileLook.settle()
            if (ok)
                fileLook.page = reply.picture
        })
    }
    function read(asked: string, from: string): void {
        reached = from
        if (settled || drawsItself(file))
            settle()
        Core.call("files.details", { path: from }, (ok, reply) => {
            if (fileLook.path !== asked)
                return
            fileLook.details = ok ? reply : null
            if (ok && reply.textual)
                fileLook.readPeek(asked, from)
            else if (ok && reply.kind === "pdf" && fileLook.file.kind !== "pdf")
                fileLook.readPage(asked, from)
            const waitsForMore = ok && (reply.textual || reply.kind === "pdf")
            if (fileLook.settled || !waitsForMore)
                fileLook.settle()
        })
        if (file.textual)
            readPeek(asked, from)
        if (file.kind === "pdf")
            readPage(asked, from)
    }

    onWholeChanged: {
        if (whole && peeking && !(settled && peekWhole))
            askPeek(path, reached)
    }
    onFileChanged: {
        if (shown !== null && file?.path === shown.path)
            shown = file
    }
    onPathChanged: {
        details = null
        reached = ""
        peeking = false
        if (path === "") {
            clearContents()
            shown = null
            return
        }
        const asked = path
        if (!packed)
            read(asked, asked)
        else if (unpackable(file))
            Core.call("files.unpack", { path: asked, preview: true }, (ok, reply) => {
                if (fileLook.path !== asked)
                    return
                if (ok)
                    fileLook.read(asked, reply.path)
                else
                    fileLook.settle()
            })
        else
            settle()
    }
}
