pragma ComponentBehavior: Bound
import QtQuick

Topic {
    id: topic

    required property string of
    required property bool followed
    property bool known: false
    property var keptData: ({})
    property var keptList: []

    function keep(): void {
        if (!ready)
            return
        keptData = data
        keptList = list
        known = true
    }

    name: followed ? of : ""
    onChanged: Qt.callLater(topic.keep)
    onListChanged: Qt.callLater(topic.keep)
}
