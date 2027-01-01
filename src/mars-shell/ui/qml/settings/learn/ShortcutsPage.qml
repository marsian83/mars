pragma ComponentBehavior: Bound
import QtQuick

SearchedGroups {
    id: page

    readonly property bool coreConnected: Core.connected
    readonly property string notices: "shortcuts"
    property var added: []
    property var live: ({})
    property string groupsLayout
    property string addedLayout
    property string recordingKey
    property int recordingAt: -1
    property string openedKey
    property var opened: null
    property string refusedKey
    property string refusal
    property int nameAsks: 0
    readonly property bool anyResettable: Object.values(live).some(binding => page.resettable(binding))
    readonly property var nothing: ({ key: "", description: "", combos: [], keys: [], defaults: [], state: "default", editable: false, demo: "" })
    readonly property bool addedShown: words.length === 0 || added.some(item => page.matches(item))

    function keyOf(binding: var, group: string): string {
        return binding.id ?? `${group}\t${binding.description}`
    }
    function searchText(binding: var): string {
        const keys = Array.from(binding.combos, combo => Array.from(combo).join(" ")).join(" ")
        return `${binding.description} ${keys}`.toLowerCase()
    }
    function resettable(binding: var): bool {
        return ["changed", "off", "taken"].includes(binding.state)
    }
    function layoutOf(listed: var): string {
        return listed.map(group => [group.name].concat(group.items.map(item => item.key)).join("\n")).join("\n\n")
    }
    function readBindings(): void {
        if (!coreConnected)
            return
        run("hypr.bindings", {}, (ok, reply) => {
            if (ok)
                page.showBindings(reply)
        })
    }
    function showBindings(reply: var): void {
        const listed = reply.groups.map(group => ({
            name: group.name,
            items: group.bindings.map(binding => Object.assign({ group: group.name, key: page.keyOf(binding, group.name), search: page.searchText(binding) }, binding))
        }))
        const byKey = {}
        listed.forEach(group => group.items.forEach(item => byKey[item.key] = item))
        live = byKey
        showOpened(byKey)
        showGroups(listed.map(group => ({ name: group.name, items: group.items.filter(item => item.state !== "added") }))
                         .filter(group => group.items.length > 0))
        showAdded([].concat(...listed.map(group => group.items.filter(item => item.state === "added"))))
        showNotice(reply)
    }
    function showOpened(byKey: var): void {
        if (openedKey === "")
            return
        if (byKey[openedKey] === undefined) {
            openedKey = ""
            stepBack()
            return
        }
        opened = byKey[openedKey]
    }
    function open(key: string): void {
        endRecording()
        refuse("", "")
        openedKey = key
        opened = live[key]
        enterFromList(shortcutPage)
    }
    function showGroups(shown: var): void {
        const layout = layoutOf(shown)
        if (layout === groupsLayout)
            return
        groupsLayout = layout
        groups = shown
    }
    function showAdded(yours: var): void {
        const layout = layoutOf([{ name: "", items: yours }])
        if (layout === addedLayout)
            return
        addedLayout = layout
        added = yours
    }
    function showNotice(reply: var): void {
        if (reply.set_aside)
            showFailure(notices, "Your shortcuts couldn't be read. They were set aside.")
        else if (reply.problem)
            showFailure(notices, reply.problem)
        else if (failedThing === notices)
            showFailure("", "")
    }
    function refuse(key: string, why: string): void {
        refusedKey = key
        refusal = why
    }
    function record(key: string, at: int): void {
        refuse("", "")
        ++nameAsks
        recordingKey = ""
        recordingAt = at
        recordingKey = key
    }
    function stopRecording(key: string): void {
        if (recordingKey !== key)
            return
        ++nameAsks
        recordingKey = ""
        if (refusedKey === key)
            refuse("", "")
    }
    function endRecording(): void {
        if (recordingKey !== "")
            stopRecording(recordingKey)
    }
    function edit(key: string, verb: string, args: var, then: var): void {
        endRecording()
        if (failedThing === notices)
            showFailure("", "")
        edits.run(key, done => Core.call(verb, args, (ok, reply) => {
            done(ok, reply)
            if (then)
                then(ok, reply)
            page.edited(ok, reply)
        }))
    }
    function turnOnOff(on: bool, then: var): void {
        const binding = opened
        edit(binding.key, on ? "hypr.shortcut_reset" : "hypr.shortcut_set", on ? { id: binding.id } : { id: binding.id, keys: [] }, then)
    }
    function edited(ok: bool, reply: var): void {
        if (ok)
            showBindings(reply)
        else
            showFailure(notices, reply.code === "failed" ? "Saved, but Hyprland didn't take it yet. It applies the next time Hyprland reloads." : Format.failure(reply))
    }
    function askName(binding: var, modifiers: var, keycode: int): void {
        const ask = ++nameAsks
        Core.call("hypr.shortcut_name", { id: binding.id, modifiers: modifiers, keycode: keycode },
                  (ok, reply) => page.nameAnswered(ask, binding, ok, reply))
    }
    function nameAnswered(ask: int, binding: var, ok: bool, reply: var): void {
        if (ask !== nameAsks || recordingKey !== binding.key)
            return
        if (!ok || reply.refused) {
            refuse(binding.key, ok ? reply.sentence : Format.failure(reply))
            return
        }
        const at = recordingAt
        const current = live[binding.key] ?? binding
        const held = (current.family ?? null) === null && current.keys.some((keys, index) => index !== at && keys === reply.keys)
        if (held) {
            refuse(binding.key, `${reply.caps.join("+")} is already here.`)
            return
        }
        recordingKey = ""
        refuse("", "")
        const next = at < 0 || at >= current.keys.length ? current.keys.concat([reply.keys]) : current.keys.map((keys, index) => index === at ? reply.keys : keys)
        setKeys(current, next, reply.keys)
    }
    function setKeys(binding: var, keys: list<string>, modifiers: string): void {
        if ((binding.family ?? null) !== null)
            edit(binding.key, "hypr.shortcut_set", { id: binding.id, modifiers: modifiers }, null)
        else if (binding.state === "added")
            edit(binding.key, "hypr.shortcut_add", Object.assign({ id: binding.id, name: binding.added.name, keys: keys }, runOf(binding.added)), null)
        else
            edit(binding.key, "hypr.shortcut_set", { id: binding.id, keys: keys }, null)
    }
    function runOf(added: var): var {
        return added.app !== undefined ? { app: added.app } : { command: added.command }
    }

    emptyText: "No shortcuts"
    current: item => page.live[item.key] ?? item
    Component.onCompleted: readBindings()
    onCoreConnectedChanged: readBindings()

    InFlight { id: edits }

    aside: [
        ConfirmDialog { id: resetting },
        AddShortcutDialog {
            id: adder
            onSaved: reply => page.showBindings(reply)
        }
    ]

    subpages: ShortcutPage {
        id: shortcutPage
        binding: page.opened ?? page.nothing
        recordingHere: page.recordingKey !== "" && page.recordingKey === page.openedKey
        recordingAt: page.recordingAt
        refusal: page.refusedKey === page.openedKey ? page.refusal : ""
        acting: edits.running
        turnOnOff: (on, done) => page.turnOnOff(on, done)
        onRecordAsked: at => page.record(page.openedKey, at)
        onRecordCancelled: page.stopRecording(page.openedKey)
        onKeysPressed: (modifiers, keycode) => page.askName(page.opened, modifiers, keycode)
        onRemoveKeysAsked: at => page.setKeys(page.opened, page.opened.keys.filter((keys, index) => index !== at), "")
        onResetAsked: page.edit(page.openedKey, "hypr.shortcut_reset", { id: page.opened.id }, null)
        onEditAsked: {
            page.endRecording()
            adder.change(page.opened)
        }
        onRemoveAsked: page.edit(page.openedKey, "hypr.shortcut_remove", { id: page.opened.id }, null)
    }

    row: ShortcutRow {
        id: shortcut
        binding: page.live[modelData.key] ?? modelData
        visible: page.matches(modelData)
        onClicked: page.open(shortcut.modelData.key)
    }

    Column {
        width: parent.width
        visible: page.addedShown
        Header {
            text: "Your shortcuts"
            above: Tokens.groupGap
        }
        Repeater {
            model: page.added
            delegate: page.row
        }
        SettingsRow {
            title: "Open an app or run a command with keys you choose."
            titleColor: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
            trail: Component {
                Button {
                    text: "Add shortcut…"
                    filled: true
                    onClicked: adder.begin()
                }
            }
        }
    }
    Column {
        width: parent.width
        visible: page.words.length === 0
        Gap { height: Tokens.groupGap }
        SettingsRow {
            title: "Reset all shortcuts"
            trail: Component {
                Button {
                    text: "Reset all…"
                    filled: true
                    enabled: page.anyResettable && !edits.running
                    onClicked: resetting.ask("Reset all shortcuts?", "Every shortcut goes back to how Mars sets it. Shortcuts you added stay.", "Reset",
                                             () => page.edit("", "hypr.shortcut_reset", { all: true }, null))
                }
            }
        }
    }
}
