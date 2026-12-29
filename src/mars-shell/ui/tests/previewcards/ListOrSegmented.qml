import QtQuick

Item {
    property string label
    property var choices
    property string chosen
    property bool listed
    property real room

    signal picked(string key)
}
