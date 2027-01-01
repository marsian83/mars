import QtQuick

Item {
    property var post
    property string service
    property color subInk
    property bool paused
    property bool films: false
    property real share
    signal ended()
    signal failed()
    function begin(): void {}
    function end(): void {}
}
