import QtQuick

QtObject {
    readonly property string kind: "plan"
    property bool isOpen: false
    property bool running: false
    property string note
    property string problem
    property list<string> chosenAur
    signal continued()
    signal aurPicked(bases: list<string>)
    signal dismissed()

    function wait(kind: string): void { isOpen = true }
    function show(plan: var): void {
        running = false
        isOpen = true
    }
    function fail(kind: string, words: string): void {
        problem = words
        isOpen = true
    }
    function offerAur(plan: var): void {}
    function revise(plan: var): void {}
    function close(): void { isOpen = false }
    function dismiss(): void {
        close()
        dismissed()
    }
}
