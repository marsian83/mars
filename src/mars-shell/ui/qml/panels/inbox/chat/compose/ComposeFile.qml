pragma ComponentBehavior: Bound
import QtQuick

ComposeStrip {
    id: held

    required property string path
    readonly property MessageGlyphs glyphs: MessageGlyphs {}

    closeTip: "Don't send it"

    Row {
        width: parent.width
        spacing: Tokens.pad
        RoundImage {
            id: picture
            visible: status === Image.Ready
            width: visible ? Tokens.composeThumb : 0
            height: width
            source: Shell.fileUrl(held.path)
        }
        Glyph {
            visible: !picture.visible
            anchors.verticalCenter: parent.verticalCenter
            text: held.glyphs.kinds.document
        }
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width - x
            text: held.path.split("/").pop()
            elide: Text.ElideMiddle
        }
    }
}
