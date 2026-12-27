pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: searched

    required property string emptyText
    property string emptyHeading
    required property Component row
    property var groups: []
    property var current: item => item
    readonly property string typedWords: query.text.trim()
    readonly property list<string> words: plain(query.text).split(/\s+/).filter(word => word !== "")
    readonly property int firstShownGroup: groups.findIndex(group => shows(group))

    property Item focusedInList: null
    property SettingsSubpage entered: null

    function plain(text: string): string {
        return text.toLowerCase().replace(/’/g, "'")
    }
    function matches(item: var): bool {
        const text = plain(current(item).search)
        return words.every(word => text.includes(word))
    }
    function enterFromList(subpage: SettingsSubpage): void {
        focusedInList = byKeys ? null : Window.activeFocusItem
        entered = subpage
        enter(subpage.name)
        subpage.forceActiveFocus()
    }
    function backInList(): void {
        entered = null
        if (visible && focusedInList !== null)
            focusedInList.forceActiveFocus()
        focusedInList = null
    }
    function shows(group: var): bool {
        return group.items.some(item => matches(item))
    }

    Component.onCompleted: query.focusField()
    onVisibleChanged: {
        if (visible)
            query.focusField()
    }

    Connections {
        target: searched.entered
        function onVisibleChanged(): void {
            if (!searched.entered.visible)
                searched.backInList()
        }
    }

    head: Field {
        id: query
        objectName: "learn.search"
        width: parent.width
        kind: "search"
        placeholder: "Search"
        onKeyPressed: event => {
            if (event.key === Qt.Key_Escape && query.text !== "") {
                query.clear()
                event.accepted = true
            }
        }
    }

    Gap { height: Tokens.groupGap }
    EmptyState {
        visible: searched.groups.length > 0 && searched.firstShownGroup < 0
        glyph: Tokens.glyphSearch
        heading: searched.emptyHeading
        text: searched.emptyText
    }
    Repeater {
        model: searched.groups
        Column {
            id: group
            required property var modelData
            required property int index
            width: parent.width
            visible: searched.shows(modelData)
            Header {
                text: group.modelData.name
                first: group.index === searched.firstShownGroup
                above: Tokens.groupGap
            }
            Repeater {
                model: group.modelData.items
                delegate: searched.row
            }
        }
    }
}
