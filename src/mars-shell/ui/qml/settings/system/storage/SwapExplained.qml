pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: explained

    property var files: []

    readonly property real room: width - leftPadding - rightPadding
    width: parent ? parent.width : implicitWidth
    leftPadding: Tokens.pad
    rightPadding: Tokens.pad
    topPadding: Tokens.controlGap
    bottomPadding: Tokens.pad
    spacing: Tokens.pad

    function quoted(path: string): string {
        return /^[\w./-]+$/.test(path) ? path : `'${path.replace(/'/g, "'\\''")}'`
    }

    Txt {
        width: Math.min(explained.room, Tokens.readWidth)
        role: "body"
        wrapMode: Text.Wrap
        text: "Swap is room on the disk that’s used when memory runs out. This is switched off and no system setting mentions it, so there’s nothing in it to lose. If you don’t remember why it’s there, you can delete it with this command:"
    }
    Repeater {
        model: explained.files.length
        Item {
            id: line
            required property int index
            readonly property string command: `sudo rm ${explained.quoted(explained.files[index]?.path ?? "")}`
            width: explained.room
            height: Math.max(typed.implicitHeight, copy.height)
            Txt {
                id: typed
                anchors.verticalCenter: parent.verticalCenter
                width: Math.min(implicitWidth, parent.width - copy.width - Tokens.gap)
                mono: true
                wrapMode: Text.WrapAnywhere
                text: line.command
            }
            CopyWordsButton {
                id: copy
                anchors.right: parent.right
                words: line.command
            }
        }
    }
}
