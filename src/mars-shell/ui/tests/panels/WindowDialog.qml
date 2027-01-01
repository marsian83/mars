import QtQuick

Item {
    property string title
    property bool isOpen: false
    property real cardWidth
    property Item firstFocus: null
    property alias buttons: buttonBox.data
    property alias leading: leadingBox.data
    readonly property real bodyMost: 400
    readonly property real cardMost: 400
    signal dismissed()
    signal gone()

    function open(): void { isOpen = true }
    function close(): void { isOpen = false }
    function shake(): void {}
    function dismiss(): void {
        close()
        dismissed()
    }

    Item { id: buttonBox }
    Item { id: leadingBox }
}
