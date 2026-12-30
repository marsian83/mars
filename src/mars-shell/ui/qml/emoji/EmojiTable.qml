pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: emojiTable

    property var byBase: new Map()
    property var kaoNames: new Map()
    readonly property bool ready: table.ready
    signal indexed()

    function index(): void {
        const m = new Map()
        for (const r of (table.rows ? table.rows.all() : []))
            m.set(r.id, r)
        byBase = m
        indexed()
    }
    function indexKao(): void {
        const m = new Map()
        for (const r of (kaomoji.rows ? kaomoji.rows.all() : []))
            m.set(r.id, r.name)
        kaoNames = m
    }

    readonly property Topic table: Topic { name: "emoji.table" }
    readonly property Topic kaomoji: Topic { name: "emoji.kaomoji" }
    readonly property Connections tableRows: Connections {
        target: emojiTable.table.rows
        function onCountChanged() { Qt.callLater(emojiTable.index) }
        function onModelReset() { Qt.callLater(emojiTable.index) }
        function onDataChanged() { Qt.callLater(emojiTable.index) }
    }
    readonly property Connections kaomojiRows: Connections {
        target: emojiTable.kaomoji.rows
        function onCountChanged() { emojiTable.indexKao() }
    }
}
