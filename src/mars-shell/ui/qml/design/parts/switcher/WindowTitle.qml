pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: title

    property var window: null
    property int iconSize: 0
    property string role: "title"
    property real most: Infinity
    property bool saysMinimized: true

    spacing: Tokens.gap

    AppIcon {
        id: mark
        anchors.verticalCenter: parent.verticalCenter
        visible: title.iconSize > 0
        size: title.iconSize
        names: title.window && title.window.icon !== "" ? [title.window.icon] : null
    }
    Txt {
        anchors.verticalCenter: parent.verticalCenter
        width: Math.min(implicitWidth, title.most - (mark.visible ? mark.width + title.spacing : 0) - (tail.visible ? tail.width + title.spacing : 0))
        role: title.role
        elide: Text.ElideRight
        text: title.window ? title.window.title || title.window.name : ""
    }
    Txt {
        id: tail
        anchors.verticalCenter: parent.verticalCenter
        visible: title.saysMinimized && (title.window?.minimized ?? false)
        role: "sub"
        text: "Minimized"
    }
}
