pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: list

    required property PlayFacts facts
    required property PlayChanges changes
    required property RowAccordion accordion
    required property Menu menu
    property bool all: false
    property int most: atOnce
    readonly property int manyFrom: 9
    readonly property int recent: 5
    readonly property int atOnce: 40
    readonly property bool many: facts.games.length >= manyFrom
    readonly property string sought: plain(search.text)
    readonly property var others: facts.games.filter(game => game.id !== facts.playing?.id)
    readonly property var found: all && many ? others.filter(game => plain(game.name).includes(sought))
                               : many ? others.filter((game, index) => index < recent || game.id === accordion.opened) : others
    readonly property bool soughtIsPlaying: facts.playing !== null && plain(facts.playing.name).includes(sought)

    width: parent ? parent.width : implicitWidth
    onSoughtChanged: most = atOnce

    function plain(text: string): string {
        return text.normalize("NFD").replace(/[\u0300-\u036f’']/g, "").toLowerCase().trim()
    }
    function showMore(): void {
        if (most < found.length)
            most += atOnce
    }
    function showAll(): void {
        all = true
        search.focusField()
    }

    Header { text: "Only for one game" }
    Field {
        id: search
        visible: list.many && list.all
        width: parent.width
        kind: "search"
        placeholder: "Search your games"
        onKeyPressed: event => {
            if (event.key === Qt.Key_Escape && search.text !== "") {
                search.clear()
                event.accepted = true
            }
        }
    }
    Gap { visible: search.visible }
    SettingsGroup {
        Repeater {
            model: Math.min(list.many && list.all ? list.others.length : list.found.length, list.most)
            GameRow {
                required property int index
                facts: list.facts
                changes: list.changes
                accordion: list.accordion
                menu: list.menu
                game: list.found[index] ?? null
            }
        }
        SettingsRow {
            visible: list.found.length === 0
            title: list.facts.games.length === 0 ? "Games you install in Steam show up here"
                 : list.soughtIsPlaying ? `${list.facts.playing.name} is at the top, because you’re playing it` : "No game with that name is installed"
            titleColor: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
        }
        SettingsRow {
            visible: list.many && !list.all
            title: `Show All ${Format.number(list.facts.games.length)} Games`
            clickable: true
            onClicked: list.showAll()
        }
    }
}
