pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: drives

    required property FileBrowser browser
    required property ConfirmDialog confirm
    property var rows: []
    property var ejecting: ({})
    readonly property var devices: rows.filter(drive => drive.kind !== "network")
    readonly property var shares: rows.filter(drive => drive.kind === "network")
    signal connectAsked()

    function go(drive: var): void {
        if (drive.mounted && drive.path)
            browser.goTo(drive.path)
        else if (drive.can.mount)
            browser.run("drives.mount", { id: drive.id }, reply => drives.browser.goTo(reply.path))
    }
    function eject(drive: var): void {
        const share = drive.kind === "network" || drive.kind === "phone"
        const [verb, args] = share ? ["drives.disconnect", { path: drive.path }]
                           : [drive.can.eject ? "drives.eject" : "drives.unmount", { id: drive.id }]
        mark(drive.id, true)
        browser.notice = ""
        Core.call(verb, args, (ok, reply) => {
            drives.mark(drive.id, false)
            if (ok)
                return
            if (reply.code === "busy")
                drives.askAgain(drive, reply.detail?.apps ?? [])
            else
                drives.browser.notice = Format.failure(reply)
        })
    }
    function mark(id: string, on: bool): void {
        const next = Object.assign({}, ejecting)
        if (on)
            next[id] = true
        else
            delete next[id]
        ejecting = next
    }
    function askAgain(drive: var, apps: list<string>): void {
        const names = apps.length > 1 ? `${apps.slice(0, -1).join(", ")} and ${apps[apps.length - 1]}` : apps[0] ?? ""
        const words = apps.length === 0 ? "A program is still using it. Close it, then try again."
                    : apps.length === 1 ? `${names} is still using it. Close it, then try again.`
                    : `${names} are still using it. Close them, then try again.`
        confirm.ask(`“${drive.name}” is in use`, words, "Try Again", () => drives.eject(drive))
    }

    Repeater {
        model: [{ heading: "Devices", drives: drives.devices, connects: false },
                { heading: "Network", drives: drives.shares, connects: true }]
        Column {
            id: group
            required property var modelData
            width: drives.width
            visible: modelData.drives.length > 0 || modelData.connects

            Header {
                inset: Tokens.relatedGap
                text: group.modelData.heading
            }
            Repeater {
                model: group.modelData.drives
                PlaceRow {
                    id: driveRow
                    required property var modelData
                    browser: drives.browser
                    name: modelData.name
                    glyph: modelData.glyph
                    path: modelData.path ?? ""
                    opens: modelData.mounted === true
                    busy: drives.ejecting[modelData.id] === true
                    readonly property bool ejectable: (modelData.can.eject || modelData.can.unmount) && !busy
                    readonly property string ejectWord: modelData.kind === "network" ? "Disconnect" : "Eject"
                    choices: ejectable ? [[ejectWord, () => drives.eject(modelData)]] : []
                    onClicked: drives.go(modelData)
                    trail: GlyphButton {
                        visible: driveRow.ejectable
                        glyph: Tokens.glyphEject
                        glyphSize: Tokens.iconSize
                        tip: driveRow.ejectWord
                        onClicked: drives.eject(driveRow.modelData)
                    }
                }
            }
            PlaceRow {
                visible: group.modelData.connects
                browser: drives.browser
                name: "Connect to Server…"
                glyph: "connect"
                opens: false
                onClicked: drives.connectAsked()
            }
        }
    }
}
