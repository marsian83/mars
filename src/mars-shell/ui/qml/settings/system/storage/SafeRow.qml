pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property StorageFacts facts
    required property StorageWords words
    required property StorageRemoval removal
    required property string key
    property string more: ""
    readonly property var told: facts.row(key)
    readonly property real smallest: 1e6
    readonly property bool counted: told.known === "now"
    readonly property bool allInUse: counted && told.safe_bytes === 0 && told.used_by.length > 0
    readonly property bool nothingToFree: counted && !allInUse && told.safe_bytes < smallest
    readonly property bool partKept: !nothingToFree && counted && told.safe_bytes < told.bytes && Format.bytes(told.safe_bytes) !== Format.bytes(told.bytes)
    readonly property bool removable: !allInUse && !nothingToFree && removal.offers(key)
    readonly property string stayed: key === "trash" ? removal.trashTrouble : words.whatStayed(removal.job(key))

    objectName: "storage." + key
    size: "tall"
    title: words.title(told)
    sub: stayed !== "" ? stayed : allInUse ? words.inUse(told) : nothingToFree ? words.whyNothing(told) : partKept ? words.whyKept(told) : more !== "" ? more : words.sub(told)
    subError: stayed !== ""
    subLines: 2
    subNum: true
    extra: Component {
        StorageSize {
            text: row.words.size(row.partKept && !row.allInUse ? row.told.safe_bytes : row.told.bytes, row.told.known)
            known: row.told.known
        }
    }
    trail: allInUse ? usedMark : removable ? removeButton : null

    function takeFocus(): void {
        nextItemInFocusChain().forceActiveFocus(Qt.TabFocusReason)
    }

    Component {
        id: removeButton
        ProgressButton {
            objectName: row.objectName + ".remove"
            width: pillWidth
            squared: true
            label: row.key === "trash" ? "Empty…" : row.told.asks_first ? "Remove…" : "Remove"
            spoken: row.key === "trash" ? "Empty the Trash" : `Remove ${row.title}`
            busy: row.removal.busy(row.key)
            blocked: row.counted && !row.facts.disk?.counting ? "" : "Still counting"
            onClicked: row.removal.remove(row.key)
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
