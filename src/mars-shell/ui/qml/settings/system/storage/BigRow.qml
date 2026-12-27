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
    readonly property var openable: ["games", "mars_builds", "projects", "coding_tools", "ai_models", "apps", "app_data", "logs"]
    readonly property var told: facts.row(key)
    readonly property string folder: told.folder ?? ""
    readonly property bool holdsSeveral: openable.includes(key) && told.items > 0
    readonly property bool opens: holdsSeveral && told.known === "now"
    readonly property bool leaves: !holdsSeveral && folder !== ""

    objectName: "storage." + key
    size: "tall"
    title: words.title(told)
    sub: words.sub(told)
    subNum: true
    spokenTrail: words.size(told.bytes, told.known)
    clickable: opens || leaves
    chevron: leaves
    tip: leaves ? "Open in Files" : ""
    expanded: opens && accordion.opened === key
    onClicked: {
        if (opens)
            accordion.toggle(row, key)
        else
            host.launch("explorer.show", { folders: [folder] }, null)
    }
    extra: Component {
        StorageSize {
            text: row.spokenTrail
            known: row.told.known
        }
    }
    detail: opens ? insideList : null

    Component {
        id: insideList
        StorageInside {
            words: row.words
            host: row.host
            rowId: row.key
            whole: row.told.bytes
            followed: row.seen && row.expanded
        }
    }
}
