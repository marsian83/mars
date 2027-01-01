import QtQuick

Item {
    property int maxHeight
    default property alias rows: column.data

    height: Math.min(column.implicitHeight, maxHeight)

    Flickable {
        objectName: "scroller"
        anchors.fill: parent
        contentHeight: column.implicitHeight
        boundsBehavior: Flickable.StopAtBounds

        Column {
            id: column
            width: parent.width
        }
    }
}
