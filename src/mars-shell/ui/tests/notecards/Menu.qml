import QtQuick

Item {
    signal closed()

    function popup(anchor: Item, x: real, y: real, rows: var, heading: string): void {}
}
