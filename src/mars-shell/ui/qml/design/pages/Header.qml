pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: header
    property string text
    property string role: "header"
    property bool first: false
    property bool busy: false
    property int above: Tokens.headerAbove
    property int below: Tokens.headerBelow
    property int inset: Tokens.rowInset
    property Component trail: null
    readonly property bool boxed: busy || trail !== null
    readonly property real rowHeight: Math.max(boxed ? Tokens.headerBox : 0, label.implicitHeight, trailer.height)
    width: parent ? parent.width : implicitWidth
    implicitHeight: (first ? 0 : above) + rowHeight + below
    readonly property Item flashArea: flashBox
    RoundedBox {
        id: flashBox
        y: label.y - header.below
        width: header.width
        height: header.rowHeight + 2 * header.below
        radius: Tokens.control
        color: "transparent"
    }
    Txt {
        id: label
        x: header.inset
        y: header.first ? 0 : header.above
        width: Math.max(0, header.width - 2 * header.inset - (header.boxed ? trailer.width + Tokens.headerBelow : 0))
        height: header.rowHeight
        elide: Text.ElideRight
        role: header.role
        text: header.text
    }
    Loader {
        id: trailer
        sourceComponent: header.trail
        active: header.trail !== null
        anchors.right: parent.right
        anchors.rightMargin: header.inset
        y: label.y + (label.height - height) / 2
    }
    Spinner {
        visible: header.busy
        spinning: header.busy
        anchors.right: parent.right
        anchors.rightMargin: header.inset + 5
        y: label.y + (label.height - height) / 2
    }
}
