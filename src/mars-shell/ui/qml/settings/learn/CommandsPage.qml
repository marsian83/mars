pragma ComponentBehavior: Bound
import QtQuick

SearchedGroups {
    id: page

    readonly property bool coreConnected: Core.connected
    readonly property var nothing: ({ name: "", summary: "", runs: "", usages: [], sample: { command: "", prints: [], ends_in: "" } })
    property bool canType: false
    property var opened: nothing

    function searchText(command: var): string {
        const usages = command.usages.map(usage => `${usage.usage} ${usage.description}`).join(" ")
        return `${command.name} ${command.summary} ${command.runs} ${command.search} ${usages}`
    }
    function commandItems(commands: var): var {
        return commands.map(command => ({ title: command.summary, caps: [], command: command, search: page.searchText(command) }))
    }
    function keyItems(keys: var): var {
        return keys.map(key => ({ title: key.does, caps: key.caps, command: null, search: `${key.does} ${key.caps.join("+")} keys` }))
    }
    function readCommands(): void {
        if (coreConnected)
            run("settings.commands", {}, (ok, reply) => {
                if (ok)
                    page.show(reply)
            })
    }
    function show(reply: var): void {
        canType = reply.zsh
        const listed = reply.groups.map(group => ({ name: group.name, items: page.commandItems(group.commands) }))
        groups = reply.zsh ? listed.concat([{ name: "Keys in the terminal", items: keyItems(reply.keys) }]) : listed
        showOpened([].concat(...listed.map(group => group.items.map(item => item.command))))
    }
    function showOpened(commands: var): void {
        if (opened.name === "")
            return
        opened = commands.find(command => command.name === opened.name) ?? nothing
        if (opened.name === "")
            stepBack()
    }
    function open(command: var): void {
        opened = command
        enterFromList(commandPage)
    }

    emptyHeading: `No commands for “${typedWords}”`
    emptyText: "Try another word, such as files or battery."
    Component.onCompleted: readCommands()
    onCoreConnectedChanged: readCommands()

    InFlight { id: typing }

    subpages: CommandPage {
        id: commandPage
        command: page.opened
        canType: page.canType
        onTypeAsked: usage => typing.run(`${page.opened.name} ${usage}`,
                                         done => page.launch("settings.type_command", { command: page.opened.name, usage: usage }, done))
    }

    row: SettingsRow {
        id: row
        required property var modelData
        readonly property bool command: modelData.command !== null
        objectName: command ? "commands." + modelData.command.name : ""
        visible: page.matches(modelData)
        title: modelData.title
        clickable: command
        takesKeys: true
        chevron: command
        onClicked: page.open(modelData.command)
        trail: command ? commandName : keyCaps
        spokenTrail: command ? modelData.command.name : ""

        Component {
            id: commandName
            Txt {
                mono: true
                role: "body"
                text: row.modelData.command.name
            }
        }
        Component {
            id: keyCaps
            KeyCombos { combos: [row.modelData.caps] }
        }
    }
}
