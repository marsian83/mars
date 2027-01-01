import QtQuick

FocusScope {
    property string text
    property string placeholder
    property bool mono
    property bool password
    property bool error
    readonly property bool focused: activeFocus
    signal edited(string text)
    signal accepted()
    signal keyPressed(var event)

    height: 10
    Keys.onPressed: event => keyPressed(event)
    function focusField(): void { forceActiveFocus() }
    function setText(value: string): void { text = value }
    function clear(): void { text = "" }
    function type(value: string): void {
        text = value
        edited(value)
    }
}
