pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: side

    required property string current
    required property var categories
    required property int updatesWaiting
    required property bool vaur
    readonly property string query: search.text.trim() === "" ? "" : search.text
    readonly property var fixedPlaces: [
        { place: "today", name: "Today", glyph: Tokens.glyphToday, waiting: 0, category: false },
        { place: "installed", name: "Installed", glyph: Tokens.glyphInstalled, waiting: updatesWaiting, category: false },
        { place: "extensions", name: "Extensions", glyph: Tokens.glyphExtensions, waiting: 0, category: false }
    ]
    readonly property var entries: fixedPlaces.concat(categories.map(category => ({ place: `category:${category.id}`, name: category.name, glyph: category.glyph, waiting: 0, category: true })))
    signal picked(string place)
    signal stepAsked()
    signal vaurToggled(bool on)

    function typeIntoSearch(letter: string): void {
        search.setText(search.text + letter)
        search.focusField()
    }
    function clearSearch(): void { search.clear() }

    Column {
        id: tools
        x: Tokens.pad
        y: Tokens.pad
        width: side.width - 2 * Tokens.pad

        Field {
            id: search
            width: parent.width
            kind: "search"
            placeholder: "Search apps and packages"
            onKeyPressed: event => {
                if (event.key === Qt.Key_Down) {
                    event.accepted = true
                    side.stepAsked()
                }
            }
        }
        Gap { wide: false }
        Group {
            width: tools.width
            SettingsRow {
                id: filterRow
                readonly property string details: "This filter resets when the Store closes. It sends AUR package names to VAUR. AUR results must match a version VAUR lists as reviewed. "
                                                  + "Installs and selected updates require an exact match for every AUR build file, including those for dependencies. "
                                                  + "A match doesn't guarantee safety. Read the build scripts before installing."
                title: "VAUR filter"
                titleLines: 2
                sub: "AUR search, installs and updates"
                size: "tall"
                tip: StorePlanning.id !== "" ? "Wait for the current install plan to finish." : ""
                titleTrail: Component {
                    InfoMark {
                        heading: filterRow.title
                        text: filterRow.details
                    }
                }
                trail: Component {
                    Switch {
                        enabled: StorePlanning.id === ""
                        activeFocusOnTab: true
                        Accessible.name: filterRow.title
                        Accessible.description: filterRow.details
                        checked: side.vaur
                        onToggled: on => side.vaurToggled(on)
                    }
                }
            }
        }
        Gap { wide: false }
    }

    ScrollBox {
        x: tools.x
        y: tools.y + tools.height
        width: tools.width
        height: Math.max(0, side.height - y - Tokens.pad)

        Repeater {
            model: side.entries
            Column {
                id: entry
                required property var modelData
                required property int index
                width: parent.width
                Header {
                    visible: entry.modelData.category && !side.entries[entry.index - 1].category
                    text: "Categories"
                }
                ListRow {
                    id: row
                    padX: Tokens.pad
                    selected: side.query === "" && entry.modelData.place === side.current
                    onClicked: side.picked(entry.modelData.place)
                    SideLabel {
                        glyph: entry.modelData.glyph
                        text: entry.modelData.name
                        strong: row.selected
                        Txt {
                            visible: entry.modelData.waiting > 0
                            role: "sub"
                            num: true
                            text: Format.number(entry.modelData.waiting)
                        }
                    }
                }
            }
        }
    }

    Hairline {
        vertical: true
        anchors.right: parent.right
        height: parent.height
    }
}
