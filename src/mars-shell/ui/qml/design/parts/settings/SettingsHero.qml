pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: hero

    required property string name
    required property string words
    default property alias picture: pictureBox.data
    property alias trail: trailBox.data
    readonly property int room: 14

    width: parent ? parent.width : implicitWidth
    implicitHeight: Math.max(pictureBox.height, wordsColumn.height) + 2 * room

    Item {
        id: pictureBox
        x: Tokens.pad
        width: childrenRect.width
        height: childrenRect.height
        anchors.verticalCenter: parent.verticalCenter
    }
    Column {
        id: wordsColumn
        x: pictureBox.x + pictureBox.width + Tokens.pad
        width: trailBox.x - x - Tokens.gap
        anchors.verticalCenter: parent.verticalCenter
        Txt {
            id: title
            width: parent.width
            horizontalAlignment: Text.AlignLeft
            role: "title"
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            text: hero.name
            TipHover { text: title.truncated ? hero.name : "" }
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignLeft
            role: "sub"
            wrapMode: Text.Wrap
            text: hero.words
        }
    }
    Row {
        id: trailBox
        anchors.right: parent.right
        anchors.rightMargin: Tokens.rowInset
        anchors.verticalCenter: parent.verticalCenter
        spacing: Tokens.controlGap
    }
}
