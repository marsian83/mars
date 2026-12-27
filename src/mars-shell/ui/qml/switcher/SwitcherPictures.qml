pragma ComponentBehavior: Bound
import QtQuick

SwitcherDesign {
    id: board

    readonly property var plan: TileRows.plan(switcher.sizes, Qt.size(width * Tokens.switcherPanelShare, height * Tokens.switcherPanelShare), {
        gap: Tokens.gap,
        around: 2 * Tokens.pad,
        below: Tokens.pad + Tokens.switcherTileIcon + Tokens.pad,
        tallest: Tokens.switcherTileHeight,
        least: Tokens.switcherTileLeast,
        step: Tokens.switcherTileShrinkPx,
        narrow: Tokens.switcherTileNarrow,
        wide: Tokens.switcherTileWide
    })

    function addressAt(x: real, y: real): string {
        for (let i = 0; i < tiles.count; ++i)
            if (within(tiles.itemAt(i), x, y))
                return switcher.windows.get(i).address
        return within(panel, x, y) ? switcher.selected : ""
    }

    Glass {
        id: panel
        anchors.centerIn: parent
        inset: Tokens.pad
        width: board.plan.width + 2 * (inset + hairline)
        height: board.plan.height + 2 * (inset + hairline)

        Repeater {
            id: tiles
            model: board.switcher.windows

            PictureTile {
                required property var model
                required property int index
                readonly property rect place: board.plan.places[index] ?? Qt.rect(0, 0, 0, 0)
                x: place.x
                y: place.y
                width: place.width
                height: place.height
                pictureHeight: board.plan.pictureHeight
                capture: board.switcher.capture
                window: model
                still: board.switcher.stillOf(index)
                picked: index === board.switcher.pickedAt
            }
        }
    }
}
