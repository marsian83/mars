pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property StorageFacts facts
    required property StorageWords words
    required property string key
    property string more: ""
    readonly property var told: facts.row(key)
    readonly property real smallest: 1e6
    readonly property bool counted: told.known === "now"
    readonly property bool allInUse: counted && told.safe_bytes === 0 && told.used_by.length > 0
    readonly property bool nothingToFree: counted && !allInUse && told.safe_bytes < smallest
    readonly property bool partKept: !nothingToFree && counted && told.safe_bytes < told.bytes && Format.bytes(told.safe_bytes) !== Format.bytes(told.bytes)

    objectName: "storage." + key
    size: "tall"
    title: words.title(told)
    sub: allInUse ? words.inUse(told) : nothingToFree ? words.nothingToFree : partKept ? words.whyKept(told) : more !== "" ? more : words.sub(told)
    subLines: 2
    subNum: true
    extra: allInUse ? usedMark : null
    trail: Component {
        StorageSize {
            text: row.words.size(row.partKept && !row.allInUse ? row.told.safe_bytes : row.told.bytes, row.told.known)
            known: row.told.known
        }
    }
    Component {
        id: usedMark
        Txt {
            role: "caption"
            text: "In use"
        }
    }
}
