pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property var extension
    required property var reported
    required property var devices
    required property bool bluetoothOff
    required property SettingsPage host
    required property ExtensionJobs jobs
    required property RowAccordion accordion
    required property ExtensionUses uses
    required property Menu menu
    required property bool seen
    readonly property string extensionId: extension.id ?? ""
    readonly property string pkg: extension.package ?? ""
    readonly property string thing: `ext.${extensionId}`
    readonly property string stage: jobs.stageOf(pkg, standing.name)
    readonly property bool removing: jobs.works(pkg, standing.name)
    readonly property bool followsStore: seen && pkg !== "" && (expanded || removing)
    readonly property bool removable: appTopic.data.removable === true
    readonly property var bytes: appTopic.data.installed?.size ?? null
    readonly property string diskSize: bytes !== null ? Format.bytes(bytes) : ""

    function setOn(on: bool, done: var): void {
        host.runFor(thing, "ext.switch", { id: extensionId, on: on }, done)
    }
    function send(verb: string, args: var): void {
        acting.run(verb, done => host.runFor(thing, verb, args, done))
    }
    function connectTo(device: var): void {
        host.runFor(thing, "bluetooth.connect", { device: device.id }, null)
    }
    function connectFrom(button: Item): void {
        if (standing.away.length === 1)
            connectTo(standing.away[0])
        else
            menu.under(button, standing.away.map(device => [device.name, () => row.connectTo(device)]), "")
    }
    function act(button: Item): void {
        switch (standing.action) {
        case "turn_on": return setOn(true, null)
        case "start_again": return send("ext.restart", { id: extensionId })
        case "line": return send(`ext.${extensionId}.${standing.line.button.verb}`, {})
        case "open_panel":
        case "open_controls": return send("ext.open", { id: extensionId })
        case "turn_on_bluetooth": return send("bluetooth.power", { on: true })
        case "connect": return connectFrom(button)
        }
    }

    objectName: "extensions." + extensionId
    size: "tall"
    leadSize: Tokens.extensionPicture
    leadDimmed: !standing.on
    lead: Tokens.glyphExtensions
    iconNames: pkg !== "" ? [pkg] : null
    title: standing.name
    sub: stage !== "" ? stage : standing.words
    subTone: stage !== "" ? "" : standing.tone
    clickable: true
    expanded: accordion.opened === extensionId
    onClicked: accordion.toggle(row, extensionId)
    trail: Component {
        Switch {
            objectName: row.objectName + ".switch"
            Accessible.name: standing.name
            checked: standing.on
            act: (on, done) => row.setOn(on, done)
        }
    }
    detail: Component {
        Item {
            implicitHeight: aboutIt.implicitHeight
            ExtensionAbout {
                id: aboutIt
                x: row.wordsX
                width: parent.width - x - Tokens.pad
                trouble: standing.stopped ? "It stopped several times in a row. Mars tries again every few minutes." : ""
                summary: row.extension.summary ?? ""
                uses: row.uses.linesOf(row.extension.uses ?? ({}), row.extension.devices ?? "")
                size: row.diskSize

                ProgressButton {
                    id: mainButton
                    objectName: row.objectName + ".main"
                    visible: standing.action !== ""
                    primary: true
                    leading: true
                    label: standing.actionLabel
                    busy: (standing.action === "connect" && standing.connecting !== null) || slow.shown
                    onClicked: row.act(mainButton)
                }
                Button {
                    objectName: row.objectName + ".store"
                    filled: true
                    text: "See in Store"
                    onClicked: row.host.run("store.open", { page: `app:pkg:${row.pkg}` }, null)
                }
                ProgressButton {
                    id: removeButton
                    objectName: row.objectName + ".remove"
                    visible: row.removable || row.removing
                    opacity: visible ? 1 : 0
                    Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
                    squared: true
                    leading: true
                    label: "Remove…"
                    busy: row.jobs.turnsFor(row.pkg, standing.name)
                    blocked: row.jobs.blockedWords(row.pkg, standing.name)
                    progress: row.jobs.progressOf(row.pkg, standing.name)
                    cancellable: row.removing && row.jobs.cancellable
                    onClicked: row.jobs.askRemove(removeButton, row.pkg, standing.name, row.diskSize)
                    onCancelled: row.jobs.cancel()
                }
            }
        }
    }

    ExtensionStanding {
        id: standing
        extension: row.extension
        reported: row.reported
        devices: row.devices
        bluetoothOff: row.bluetoothOff
    }
    InFlight { id: acting }
    Pending { id: slow; active: acting.running }
    Topic {
        id: appTopic
        name: row.followsStore ? `store.app/pkg:${row.pkg}` : ""
    }
}
