import QtQuick

Item {
    property string typed
    property bool editable
    property string hint
    property color ground
    readonly property real upright: 1
    function clear(): void { typed = "" }
    function focusField(): void {}
}
