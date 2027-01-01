pragma ComponentBehavior: Bound
import QtQuick

Popover {
    id: center
    name: "notifications"

    readonly property int cardWidth: 380
    readonly property int listMax: 640

    readonly property bool dnd: !!state.data.dnd
    readonly property real dndUntil: state.data.dnd_until ?? 0
    property var groups: []
    property var afterGone: null
    readonly property bool shortcutsShown: barTopic.data.shortcuts ?? true
    readonly property var surfaces: [toasts, toasts.menu]
    property string menuFor
    readonly property NoteChoices choices: NoteChoices {
        onChosen: (app, change) => Core.call("notify.app", Object.assign({ key: app }, change), center.logged("app"))
        onSettingsAsked: center.closeThen(() => Launch.call("settings.open", { page: "notifications" }, center.logged("settings")))
    }

    function regroup(): void {
        const by = {}
        const out = []
        for (const r of historyTopic.list) {
            if (!(r.group in by)) {
                by[r.group] = { id: r.group, app: r.app, notes: [] }
                out.push(by[r.group])
            }
            by[r.group].notes.push(r)
        }
        groups = out
        for (let i = 0; i < groupsShown.count; i++)
            (groupsShown.itemAt(i) as Column)?.forceLayout()
    }

    function logged(what: string): var { return Core.logged(`notifications: ${what}`) }
    function activate(note: var): void {
        Launch.call("notify.invoke", { id: note.id, key: "default" }, logged("invoke"))
        if (note["default"] && isOpen)
            close()
    }
    function action(note: var, key: string): void { Launch.call("notify.invoke", { id: note.id, key: key }, logged("invoke")) }
    function copyCode(note: var): void { Core.call("notify.copy_code", { id: note.id }, logged("copy")) }
    function dismiss(note: var, card: NoteCard): void {
        replyDrafts.drop(note.id)
        const report = logged("dismiss")
        Core.call("notify.dismiss", { id: note.id }, (ok, error) => {
            report(ok, error)
            if (!ok && card.back)
                card.back()
        })
    }
    function reply(note: var, text: string): void { Core.call("notify.reply", { id: note.id, text: text }, logged("reply")) }
    function clear(group: var): void {
        if (group === null)
            Core.call("notify.clear", {}, logged("clear"))
        else
            Core.call("notify.clear_group", { group: group }, logged("clear"))
    }
    function setDnd(on: bool, hours: int): void {
        const asked = { on: on, from: "center" }
        if (hours > 0)
            asked.for_s = hours * 3600
        Core.call("notify.dnd", asked, logged("dnd"))
    }

    function closeThen(act: var): void {
        if (!inUse) {
            act()
            return
        }
        afterGone = act
        close()
    }
    onOpening: {
        afterGone = null
        if (shortcutsShown)
            shortcuts.readKeys()
    }
    onGone: {
        const act = afterGone
        afterGone = null
        if (act)
            act()
    }

    onKeyPressed: event => {
        if (event.key === Qt.Key_Delete && (event.modifiers & Qt.ControlModifier)) {
            center.clear(null)
            event.accepted = true
        }
    }

    Topic { id: state; name: "notify" }
    Topic { id: historyTopic; name: "notify.list" }
    Topic { id: barTopic; name: "bar" }
    Connections {
        target: historyTopic
        function onListChanged() { center.regroup() }
    }
    Component.onCompleted: regroup()
    KeyedRows { id: groupRows; from: center.groups }

    QuietTold {
        id: quietTold
        notify: state.data
    }
    Menu {
        id: noteMenu
        parent: center.contentItem
        onClosed: center.menuFor = ""
    }
    ReplyDrafts { id: replyDrafts }
    Toasts {
        id: toasts
        history: historyTopic
        handlers: center
        drafts: replyDrafts
    }

    PanelCard {
        id: card
        cardWidth: center.cardWidth

        Header {
            first: true
            role: "headline"
            text: "Notifications"
            trail: Component {
                TimedPill {
                    panel: center
                    tapAwayArea: card
                    name: "notifications.dnd"
                    glyph: Tokens.glyphMoon
                    text: "Do Not Disturb"
                    on: center.dnd
                    until: center.dndUntil
                    onTip: "On: new ones arrive here quietly"
                    hourTip: hours => hours === 1 ? "Quiet for an hour" : `Quiet for ${hours} hours`
                    alwaysTip: "Quiet until you turn it off"
                    onChose: hours => center.setDnd(true, hours)
                    onTurnedOff: center.setDnd(false, 0)
                }
            }
        }

        QuietNow {
            told: quietTold
            onLiftAsked: Core.call("notify.lift", {}, center.logged("lift"))
        }
        QuietLine {
            objectName: "notifications.missed"
            x: Tokens.rowInset
            width: parent.width - 2 * x
            shown: quietTold.missedWords !== ""
            glyph: Tokens.glyphMoon
            text: quietTold.missedWords
        }
        PauseAsk {
            width: parent.width
            following: center.inUse
        }

        ScrollBox {
            id: list
            width: parent.width
            maxHeight: center.listMax
            visible: center.groups.length > 0
            Repeater {
                id: groupsShown
                model: groupRows.rows
                Column {
                    id: group
                    required property var row
                    width: list.width
                    KeyedRows { id: noteRows; from: group.row.notes }
                    Header {
                        text: group.row.app
                        trail: Component {
                            Button {
                                kind: "plain"
                                text: "Clear"
                                height: Tokens.headerBox
                                onClicked: center.clear(group.row.id)
                            }
                        }
                    }
                    Repeater {
                        model: noteRows.rows
                        NoteCard {
                            id: noteCard
                            required property var row
                            required property int index
                            objectName: "notifications.card." + row.id
                            width: list.width
                            note: row
                            drafts: replyDrafts
                            gap: index > 0 ? 6 : 0
                            onActivate: center.activate(row)
                            onAction: key => center.action(row, key)
                            onCopyCode: center.copyCode(row)
                            onDismiss: center.dismiss(row, noteCard)
                            onReplied: text => center.reply(row, text)
                            choosing: center.menuFor === row.id
                            onChoicesAsked: button => {
                                center.menuFor = row.id
                                noteMenu.popup(button, button.width / 2, button.height, center.choices.rowsFor(row), center.choices.headingFor(row))
                            }
                        }
                    }
                }
            }
        }

        Item {
            visible: center.groups.length > 1
            width: parent.width
            height: clearAll.height + 8
            Button {
                id: clearAll
                objectName: "notifications.clearAll"
                y: 8
                kind: "plain"
                filled: true
                text: "Clear All"
                width: parent.width
                onClicked: center.clear(null)
            }
        }

        EmptyState {
            visible: center.groups.length === 0
            glyph: Tokens.glyphBell
            text: "No notifications"
        }

        Shortcuts {
            id: shortcuts
            width: parent.width
            visible: center.shortcutsShown
            closeThen: act => center.closeThen(act)
        }
    }
}
