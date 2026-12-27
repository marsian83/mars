pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: hero

    required property string name
    required property string icon
    required property string about
    property alias actions: actionRow.data
    readonly property int pictureSize: 72

    width: parent ? parent.width : implicitWidth
    implicitHeight: Math.max(picture.height, words.height) + Tokens.groupGap

    AppIcon {
        id: picture
        x: Tokens.pad
        size: hero.pictureSize
        names: [hero.icon]
    }
    Column {
        id: words
        x: picture.x + picture.width + Tokens.groupGap
        y: (picture.height - Math.min(height, picture.height)) / 2
        width: actionRow.x - x - Tokens.gap
        Txt {
            id: title
            width: parent.width
            horizontalAlignment: Text.AlignLeft
            role: "headline"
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
            num: true
            wrapMode: Text.Wrap
            text: hero.about
        }
    }
    Row {
        id: actionRow
        anchors.right: parent.right
        anchors.rightMargin: Tokens.pad
        y: (picture.height - height) / 2
        spacing: Tokens.gap
    }
}
