pragma ComponentBehavior: Bound
import QtQuick
import Mars.Kit

SettingsRow {
    id: row

    required property var place
    required property var sessions
    required property Extension ext
    required property string missed
    property var known: null
    readonly property var running: sessions.filter(s => s.folder === place.folder && (s.from_afar || (known ?? []).some(chat => chat.id === s.id)))
    readonly property var saved: (known ?? []).filter(chat => !running.some(s => s.id === chat.id))
    readonly property string runningIds: running.map(s => s.id).join(" ")
    signal sessionPicked(var session)
    signal chatPicked(var chat)

    function read(): void {
        ext.call("remote_chats", { folder: place.folder }, (ok, r) => {
            if (ok)
                row.known = r.chats
        })
    }

    size: "tall"
    indent: true
    lead: Kit.tokens.glyphFolder
    title: place.title
    tip: place.tip
    sub: place.sub
    subTone: place.tone
    subDot: place.ready ? "on" : ""
    clickable: true
    trail: place.switches ? power : place.trusts ? trust : null
    onExpandedChanged: {
        if (expanded)
            read()
    }
    onRunningIdsChanged: {
        if (expanded)
            read()
    }

    Component {
        id: power
        Switch {
            objectName: row.objectName + ".switch"
            checked: row.place.on
            act: (on, done) => row.ext.call("remote_switch", { folder: row.place.folder, on: on }, (ok, r) => done(ok, r))
        }
    }
    Component {
        id: trust
        PillButton {
            objectName: row.objectName + ".trust"
            text: "Trust…"
            tip: "Claude asks you in a terminal"
            onClicked: row.ext.call("remote_trust", { folder: row.place.folder })
        }
    }

    detail: Component {
        Column {
            Repeater {
                model: row.running
                SettingsRow {
                    required property var modelData
                    required property int index
                    objectName: `${row.objectName}.running.${index}`
                    nested: true
                    size: "tall"
                    title: modelData.title
                    sub: row.missed === modelData.id ? "Couldn't open it in your browser" : modelData.sub
                    subTone: modelData.needs_you ? "attention" : ""
                    subDot: "on"
                    clickable: true
                    onClicked: row.sessionPicked(modelData)
                }
            }
            Repeater {
                model: row.saved
                SettingsRow {
                    required property var modelData
                    required property int index
                    objectName: `${row.objectName}.saved.${index}`
                    nested: true
                    size: "tall"
                    title: modelData.title
                    sub: row.missed === modelData.id ? "Couldn't open a terminal" : modelData.sub
                    clickable: true
                    onClicked: row.chatPicked(modelData)
                }
            }
            SettingsRow {
                visible: row.known !== null && row.running.length + row.saved.length === 0
                nested: true
                title: "No chats yet"
                sub: "Start one here from the Claude app"
            }
        }
    }
}
