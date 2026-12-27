pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: inside

    required property StorageWords words
    required property SettingsPage host
    required property string rowId
    required property real whole
    required property bool followed
    property var items: []
    readonly property real smallestRest: 1e6
    readonly property real rest: whole - items.reduce((sum, item) => item.on_another_drive ? sum : sum + item.bytes, 0)
    readonly property bool hasGames: items.some(item => item.id.startsWith("game:"))

    function told(): void {
        if (topic.list.length > 0)
            items = topic.list
    }

    Topic {
        id: topic
        name: inside.followed ? `storage.inside/${inside.rowId}` : ""
        onListChanged: Qt.callLater(inside.told)
    }
    Repeater {
        model: inside.items.length
        SettingsRow {
            required property int index
            readonly property var item: inside.items[index] ?? ({ id: "", name: "", bytes: 0 })
            size: "short"
            nested: true
            nestedInset: Tokens.pad + Tokens.textIndent
            title: inside.words.insideName(item)
            titleElide: Text.ElideMiddle
            sub: inside.words.insideSub(inside.rowId, item)
            value: Format.bytes(item.bytes)
            valueNum: true
        }
    }
    SettingsRow {
        visible: inside.items.length > 0 && inside.rest > inside.smallestRest
        size: "short"
        nested: true
        nestedInset: Tokens.pad + Tokens.textIndent
        title: inside.words.restName(inside.rowId)
        value: Format.bytes(inside.rest)
        valueNum: true
    }
    Item {
        width: inside.width
        height: steam.height + 2 * Tokens.pad
        visible: inside.hasGames
        Button {
            id: steam
            objectName: "storage.games.steam"
            x: Tokens.pad + Tokens.textIndent
            y: Tokens.pad
            filled: true
            text: "Uninstall in Steam"
            onClicked: inside.host.launch("spawn.open", { uri: "steam://open/games" }, null)
        }
    }
}
