pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: picker

    required property string label
    required property var choices
    required property string chosen
    required property bool listed
    required property real room
    signal picked(string key)

    width: listed ? room : Math.min(strip.implicitWidth, room)
    Header {
        visible: picker.listed
        text: picker.label
        first: true
    }
    ChoiceList {
        visible: picker.listed
        width: picker.width
        Accessible.name: picker.label
        choices: picker.choices
        chosen: picker.chosen
        onPicked: key => picker.picked(key)
    }
    Segmented {
        id: strip
        visible: !picker.listed
        Accessible.name: picker.label
        width: picker.width
        choices: picker.choices
        chosen: picker.chosen
        onPicked: key => picker.picked(key)
    }
}
