import QtQuick

Item {
    id: row
    property string title
    property string foundAs: title
    property bool clickable: true
    property bool expanded: false
    property list<string> holds: []
    property Component detail: null
    property int spokenRole: Accessible.Button
    property Item groupItem: row
    readonly property Item flashArea: row
    signal clicked()
    width: 400
    implicitHeight: 40
    Item {
        objectName: `${row.title}.keys`
        anchors.fill: parent
        activeFocusOnTab: row.clickable
    }
}
