import QtQuick

QtObject {
    readonly property string kind: "aur"
    property bool isOpen: false
    property bool running: false
    property string problem
    signal continued()
    signal dismissed()

    function show(plan: var): void {
        running = false
        isOpen = true
    }
    function close(): void { isOpen = false }
    function dismiss(): void {
        close()
        dismissed()
    }
}
