pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property PlayFacts facts
    required property PlayChanges changes
    required property RowAccordion accordion
    required property Menu menu
    required property var game
    readonly property int coverWidth: 36
    readonly property int coverHeight: 50

    leadSize: coverWidth
    leadTall: coverHeight
    leadControl: Component {
        GameCover {
            wide: row.coverWidth
            picture: row.facts.coverOf(row.game)
        }
    }
    visible: game !== null
    title: game?.name ?? ""
    holds: ["Run with"]
    sub: game === null ? "" : facts.summary(game)
    clickable: true
    expanded: game !== null && accordion.opened === game.id
    onClicked: accordion.toggle(row, game.id)
    detail: Component {
        GameDetail {
            facts: row.facts
            changes: row.changes
            menu: row.menu
            game: row.game
            nestedInset: row.leadSize + 2 * Tokens.pad
        }
    }
}
