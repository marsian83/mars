pragma ComponentBehavior: Bound
import QtQuick

Popover {
    id: menuLayer

    readonly property Menu menu: Menu {
        parent: menuLayer.contentItem
        onClosed: menuLayer.close()
    }
    readonly property Item asker: Item { parent: menuLayer.contentItem }

    hangs: false

    function over(place: rect, choices: var, heading: string): void {
        openAt(place)
        menu.over(asker, choices, heading)
        if (!menu.open)
            close()
    }
    function under(place: rect, choices: var, heading: string): void {
        openAt(place)
        menu.under(asker, choices, heading)
        if (!menu.open)
            close()
    }
    function openAt(place: rect): void {
        open([])
        asker.x = place.x
        asker.y = place.y
        asker.width = place.width
        asker.height = place.height
    }

    onClosing: if (menu.open) menu.dismiss()
}
