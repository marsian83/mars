import QtQuick

Item {
    property string name
    property bool isOpen: false
    property bool inUse: false
    readonly property Item contentItem: this
    signal keyPressed(var event)
    signal opening()
    signal gone()

    function close(): void {}
}
