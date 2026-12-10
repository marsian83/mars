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
    readonly property var surfaces: [toasts]

    function regroup(): void {
        const by = {}
        const out = []
        for (const r of historyTopic.list) {
            if (!(r.group in by)) {
                by[r.group] = { key: r.group, app: r.app, notes: [] }
                out.push(by[r.group])
            }
            by[r.group].notes.push(r)
        }
        groups = out
    }

    function logged(what: string): var { return Core.logged(`notifications: ${what}`) }
    function activate(note: var): void {
        Launch.call("notify.invoke", { id: note.id, key: "default" }, logged("invoke"))
        if (note["default"] && isOpen)
            close()
    }
    function action(note: var, key: string): void { Launch.call("notify.invoke", { id: note.id, key: key }, logged("invoke")) }
    function copyCode(note: var): void { Core.call("notify.copy_code", { id: note.id }, logged("copy")) }
    function dismiss(note: var): void {
        replyDrafts.drop(note.id)
        Core.call("notify.dismiss", { id: note.id }, logged("dismiss"))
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

    onKeyPressed: event => {
        if (event.key === Qt.Key_Delete && (event.modifiers & Qt.ControlModifier)) {
            center.clear(null)
            event.accepted = true
        }
    }

    Topic { id: state; name: "notify" }
    Topic { id: historyTopic; name: "notify.list" }
    Connections {
        target: historyTopic
        function onListChanged() { center.regroup() }
    }
    Component.onCompleted: regroup()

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
                model: center.groups
                Column {
                    id: group
                    required property var modelData
                    width: list.width
                    Header {
                        text: group.modelData.app
                        trail: Component {
                            Button {
                                kind: "plain"
                                text: "Clear"
                                height: Tokens.headerBox
                                onClicked: center.clear(group.modelData.key)
                            }
                        }
                    }
                    Repeater {
                        model: group.modelData.notes
                        NoteCard {
                            required property var modelData
                            required property int index
                            objectName: "notifications.card." + modelData.id
                            width: list.width
                            note: modelData
                            drafts: replyDrafts
                            inset: card.padding + 1
                            gap: index > 0 ? 6 : 0
                            onActivate: center.activate(modelData)
                            onAction: key => center.action(modelData, key)
                            onCopyCode: center.copyCode(modelData)
                            onDismiss: center.dismiss(modelData)
                            onReplied: text => center.reply(modelData, text)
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
    }
}
