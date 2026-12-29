import QtQuick

QtObject {
    id: topic
    property string name
    property var data: ({})
    property var list: []
    property var rows: null

    Component.onCompleted: Topics.byName[name] = topic
}
