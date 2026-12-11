pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: line

    property string name
    property string icon
    property string title
    property real most: 0
    readonly property real wordsRoom: most > 0 ? Math.max(0, most - appIcon.width - spacing) : Infinity

    visible: name !== ""
    spacing: Tokens.iconGap

    AppIcon {
        id: appIcon
        anchors.verticalCenter: parent.verticalCenter
        name: line.icon
        size: Tokens.leadIcon
    }
    Column {
        anchors.verticalCenter: parent.verticalCenter
        Txt {
            width: Math.min(implicitWidth, line.wordsRoom)
            role: "strong"
            elide: Text.ElideRight
            text: line.name
        }
        Txt {
            width: Math.min(implicitWidth, line.wordsRoom)
            role: "sub"
            visible: text !== ""
            elide: Text.ElideRight
            text: line.title
        }
    }
}
