import QtQuick

Item {
    required property Switcher switcher
    property bool followsPointer: true
    readonly property var pickedWindow: switcher.pickedWindow

    function addressAt(x: real, y: real): string {
        return ""
    }

    function within(item: Item, x: real, y: real): bool {
        return item !== null && item.contains(mapToItem(item, x, y))
    }

    function pointerAt(x: real, y: real): void {}
}
