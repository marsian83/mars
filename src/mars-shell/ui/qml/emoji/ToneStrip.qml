pragma ComponentBehavior: Bound
import QtQuick

Glass {
    id: strip

    required property Emoji panel
    required property ListView grid
    readonly property var forCell: panel.stripFor >= 0 ? panel.flat[panel.stripFor] : null
    readonly property Item lineItem: forCell ? grid.itemAtIndex(forCell.row) : null
    readonly property point cellAt: lineItem ? lineItem.mapToItem(parent, forCell.col * panel.cell, 0) : Qt.point(0, 0)
    readonly property int toneCount: 6
    readonly property real edge: 4
    readonly property real above: 14
    readonly property real below: 4

    visible: forCell !== null && lineItem !== null
    packed: true
    ground: 0.98
    width: toneCount * panel.cell + 2 * (edge + 1)
    height: panel.cell + 2 * (edge + 1)
    x: Math.max(0, Math.min(cellAt.x + panel.cell / 2 - width / 2, parent.width - width))
    y: cellAt.y - panel.cell - above >= 0 ? cellAt.y - panel.cell - above : cellAt.y + panel.cell + below

    Row {
        x: strip.edge
        y: strip.edge
        Repeater {
            model: strip.forCell ? [strip.forCell.key].concat(strip.panel.byBase[strip.forCell.key] ? strip.panel.byBase[strip.forCell.key].tones : strip.forCell.tones) : []
            Item {
                id: toneCell
                required property string modelData
                required property int index
                objectName: "emoji.tone." + index
                width: strip.panel.cell
                height: strip.panel.cell
                RoundedBox {
                    anchors.fill: parent
                    Concentric.minimum: Tokens.control
                    radius: Concentric.largest
                    color: strip.panel.stripPos === toneCell.index ? Theme.alpha(Theme.fg, Tokens.selected) : Theme.alpha(Theme.fg, 0)
                }
                Text {
                    anchors.centerIn: parent
                    text: toneCell.modelData
                    font.family: Tokens.fontEmoji
                    font.pixelSize: strip.panel.emojiPx
                }
                HoverHandler { onHoveredChanged: if (hovered) strip.panel.stripPos = toneCell.index }
                TapHandler {
                    gesturePolicy: TapHandler.ReleaseWithinBounds
                    id: toneTap
                    onTapped: {
                        strip.panel.stripPos = toneCell.index
                        strip.panel.pickTone((toneTap.point.modifiers & Qt.ControlModifier) !== 0, (toneTap.point.modifiers & Qt.ShiftModifier) !== 0)
                    }
                }
            }
        }
    }
}
