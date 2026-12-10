pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: pick

    required property var entries
    required property var suggested
    required property string chosen
    required property string placeholder
    required property string noun
    required property string name
    property var matches: (entry, query) => false
    property var idOf: entry => entry.id
    property var titleOf: entry => entry.name
    property var captionOf: entry => ""
    readonly property string query: searchField.text.trim().toLowerCase()
    readonly property var found: query === "" ? suggested : entries.filter(entry => pick.matches(entry, pick.query))
    readonly property var shown: found.slice(0, Tokens.installerPickShown)
    readonly property bool topMatchWaits: query !== "" && shown.length > 0 && !shown.some(entry => pick.idOf(entry) === pick.chosen)
    readonly property alias field: searchField
    signal chose(var entry)
    signal entered()

    implicitHeight: column.implicitHeight

    Column {
        id: column
        width: pick.width
        spacing: Tokens.gap

        Field {
            id: searchField
            width: parent.width
            kind: "search"
            focus: true
            placeholder: pick.placeholder
            onKeyPressed: event => {
                if (event.key === Qt.Key_Down && pick.shown.length > 0) {
                    event.accepted = true
                    list.enter()
                } else if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && pick.topMatchWaits) {
                    event.accepted = true
                    pick.chose(pick.shown[0])
                }
            }
        }
        Row {
            spacing: Tokens.gap
            Txt {
                role: "header"
                visible: pick.query === "" || pick.found.length > 0
                text: pick.query === "" ? InstallerWords.pick.suggested : InstallerWords.pick.matches(pick.found.length)
            }
            Txt {
                role: "caption"
                visible: pick.query === "" || pick.found.length > 0
                text: pick.query === "" ? InstallerWords.pick.searchAll(pick.entries.length, pick.noun) : InstallerWords.pick.of(pick.entries.length, pick.noun)
            }
        }
        InstallOptionList {
            id: list
            visible: pick.shown.length > 0
            entries: pick.shown
            chosen: pick.chosen
            name: pick.name
            idOf: pick.idOf
            titleOf: pick.titleOf
            captionOf: pick.captionOf
            onChose: entry => pick.chose(entry)
            onEntered: pick.entered()
        }
        Txt {
            visible: pick.shown.length === 0
            role: "empty"
            text: InstallerWords.pick.none(searchField.text.trim())
        }
    }
}
