pragma ComponentBehavior: Bound
import QtQuick
import Mars.Calculator

WindowDialog {
    id: sheet

    required property real room
    required property real roomHeight
    property string shelf: "units"
    readonly property var shelves: [{ key: "units", name: "Units" }, { key: "constants", name: "Constants" }, { key: "functions", name: "Functions" }]
    readonly property real inset: Tokens.settingsCardPad + Tokens.pad
    signal insertAsked(string text)

    title: "Browse"
    cardWidth: Math.min(Tokens.calculatorBrowseWidth, room - 2 * inset - 2 * Tokens.pad)
    firstFocus: search.input

    function show(shelf: string): void {
        sheet.shelf = shelf
        search.clear()
        open()
    }
    function choose(insertion: string): void {
        close()
        insertAsked(insertion)
    }

    BrowseList {
        id: words
        vocabulary: Engine.vocabulary
        kind: sheet.shelf === "units" ? Words.Unit : sheet.shelf === "constants" ? Words.Constant : Words.Function
        filter: search.text
    }

    Segmented {
        Accessible.name: sheet.title
        choices: sheet.shelves
        chosen: sheet.shelf
        onPicked: key => sheet.shelf = key
    }

    Field {
        id: search
        width: sheet.cardWidth
        kind: "search"
        placeholder: "Search"
    }

    Item {
        width: sheet.cardWidth
        height: Math.min(Tokens.calculatorBrowseListMost, sheet.roomHeight * Tokens.calculatorBrowseListShare)

        ScrollList {
            id: list
            width: parent.width
            height: parent.height
            model: words
            delegate: Column {
                id: entry
                required property string title
                required property string names
                required property string group
                required property bool startsGroup
                required property string insertion
                width: list.width - list.indicatorRoom

                Txt {
                    visible: entry.startsGroup
                    width: entry.width
                    leftPadding: Tokens.gap
                    topPadding: Tokens.gap
                    bottomPadding: Tokens.relatedGap
                    role: "header"
                    text: entry.group
                }
                WordRow {
                    title: entry.title
                    sub: entry.names
                    onClicked: sheet.choose(entry.insertion)
                }
            }
        }

        Txt {
            visible: words.count === 0
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "empty"
            text: "Nothing matches"
        }
    }

    buttons: Button {
        text: "Done"
        onClicked: sheet.dismiss()
    }
}
