pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property StorageFacts facts
    required property StorageWords words
    required property SettingsPage host
    required property RowAccordion accordion
    required property string key
    required property bool seen
    readonly property var told: facts.row(key)
    readonly property var inside: insideTopic.list
    readonly property bool explained: key === "unused_swap"

    objectName: "storage." + key
    size: "tall"
    title: words.title(told)
    sub: words.lookSub(told, inside)
    subLines: 2
    subNum: true
    spokenTrail: words.size(told.bytes, told.known)
    clickable: explained
    focusable: explained
    expanded: explained && accordion.opened === key
    onClicked: accordion.toggle(row, key)
    extra: Component {
        StorageSize {
            text: row.spokenTrail
            known: row.told.known
        }
    }
    trail: explained ? null : showButton
    detail: explained ? explanation : null

    Topic {
        id: insideTopic
        name: row.seen ? `storage.inside/${row.key}` : ""
    }
    Component {
        id: showButton
        Button {
            objectName: row.objectName + ".show"
            filled: true
            text: "Show"
            enabled: row.inside.length > 0
            Accessible.name: `Show ${row.title} in Files`
            onClicked: row.host.launch("explorer.show", { items: row.inside.map(item => item.path), in_open_window: true }, null)
        }
    }
    Component {
        id: explanation
        SwapExplained {
            files: row.inside
        }
    }
}
