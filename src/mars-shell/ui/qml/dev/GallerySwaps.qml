pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: board

    property bool turned: false
    property bool slow: false
    property bool sent: false
    readonly property int slowness: 10
    readonly property int closeUp: 60
    readonly property int across: 4
    readonly property var pairs: [...IconSwaps.drawings,
                                  { first: Tokens.glyphKeyboard, second: Tokens.glyphCheck },
                                  { first: Tokens.glyphArchive, second: Tokens.glyphBack }]
    readonly property point pace: slow ? Qt.point(Feels.swap.x * slowness, Feels.swap.y) : Feels.swap

    objectName: "gallery.swaps"
    width: grid.implicitWidth + 2 * Tokens.pad
    height: grid.implicitHeight + 2 * Tokens.pad
    color: Theme.bg

    component Pair: Row {
        id: row
        required property var pair
        property bool busy: false
        spacing: Tokens.gap
        Repeater {
            model: [board.closeUp, Tokens.glyph]
            Item {
                id: spot
                required property int modelData
                width: modelData * 1.5
                height: board.closeUp * 1.3
                SwapGlyph {
                    anchors.centerIn: parent
                    glyph: board.turned && !row.busy ? row.pair.second : row.pair.first
                    swap: GlyphSwap {
                        among: [row.pair.first, row.pair.second]
                        busy: board.turned && row.busy
                        feel: board.pace
                        drawing: board.sent && row.pair.second === Tokens.glyphSend ? sendOff : null
                    }
                    font.pixelSize: spot.modelData
                    color: Theme.alpha(Theme.fg, Tokens.buttonGlyphAlpha)
                }
            }
        }
    }

    Component { id: sendOff; SendOff {} }
    Grid {
        id: grid
        anchors.centerIn: parent
        columns: board.across
        Repeater {
            model: board.pairs
            Pair {
                required property var modelData
                pair: modelData
            }
        }
        Pair { busy: true; pair: ({ first: Tokens.glyphSend, second: Tokens.glyphSend }) }
    }
}
