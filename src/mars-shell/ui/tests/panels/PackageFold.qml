import QtQuick

Item {
    property string text
    property bool open
    property var model
    property Component delegate
    property real lineWidth
    signal toggled()
}
