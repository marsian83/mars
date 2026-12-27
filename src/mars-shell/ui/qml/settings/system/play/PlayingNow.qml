pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: now

    required property PlayFacts facts
    required property PlayChanges changes
    required property RowAccordion accordion
    required property Menu menu
    readonly property var playing: facts.playing ?? ({})
    readonly property var game: facts.playedGame
    readonly property bool restarting: playing.restarting === true
    readonly property var waits: restarting || game === null || !game.set_up ? [] : (playing.waits ?? []).filter(key => facts.applies(game, key))
    readonly property int minuteSeconds: 60
    readonly property int minutesOpen: playing.since ? Math.floor(Clock.minute - playing.since / minuteSeconds) : 0

    width: parent ? parent.width : implicitWidth

    function openWords(): string {
        if (restarting)
            return "Restarting"
        if (minutesOpen < 1)
            return "Just opened"
        return `Open for ${minutesOpen < minuteSeconds ? Format.count(minutesOpen, "minute", "minutes") : Format.duration(minutesOpen * minuteSeconds)}`
    }

    Header { text: "Playing now" }
    SettingsGroup {
        SettingsHero {
            name: now.playing.name ?? ""
            words: now.openWords()
            GameCover {
                readonly property int coverWidth: 52
                wide: coverWidth
                picture: now.facts.coverOf(now.game)
            }
            trail: [
                Button {
                    visible: !now.restarting && now.playing.window === true
                    kind: "primary"
                    text: "Back to Game"
                    onClicked: now.changes.backToGame()
                },
                Spinner {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: now.restarting
                    spinning: visible
                }
            ]
        }
        Loader {
            width: parent.width
            active: now.game !== null
            visible: active
            sourceComponent: PictureRows {
                facts: now.facts
                changes: now.changes
                menu: now.menu
                game: now.game
                atStart: false
                live: now.playing.live === true
            }
        }
        SettingsRow {
            id: more
            visible: now.game !== null
            title: "More for this game"
            holds: ["Run with"]
            sub: "These change the next time it starts"
            clickable: true
            expanded: now.accordion.opened === now.playing.id
            onClicked: now.accordion.toggle(more, now.playing.id)
            detail: Component {
                GameDetail {
                    facts: now.facts
                    changes: now.changes
                    menu: now.menu
                    game: now.game
                    nestedInset: Tokens.pad
                    whilePlaying: false
                }
            }
        }
        SettingsRow {
            visible: now.waits.length > 0
            title: now.waits.length === 1 ? `Restart the game to change ${now.facts.things[now.waits[0]]}` : "Restart the game to see your changes"
            sub: "Or it changes the next time you play"
            trail: Component {
                Button {
                    filled: true
                    text: "Restart Game"
                    onClicked: now.changes.restartGame()
                }
            }
        }
    }
}
