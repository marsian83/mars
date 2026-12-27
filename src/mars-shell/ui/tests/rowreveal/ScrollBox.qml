import QtQuick

Item {
    id: box
    property real maxHeight
    property bool followsFocus
    property real coveredAbove
    property real coveredBelow
    property real reach
    property Item shown: null
    property bool atTop: false
    property bool gliding: false
    signal endReached()
    function reveal(item: Item, animate: bool): void { box.shown = item }
    function toTop(): void { box.atTop = true }
}
