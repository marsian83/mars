pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: fold

    property string text
    property string note
    property bool open: false
    property var model
    property Component delegate
    readonly property real lineWidth: lines.width - lines.indicatorRoom
    signal toggled()

    spacing: Tokens.fieldGap

    DisclosureLine {
        width: fold.width
        text: fold.text
        open: fold.open
        onToggled: fold.toggled()
    }
    Reveal {
        vertical: true
        keepRoom: false
        open: fold.open

        Column {
            width: fold.width
            spacing: Tokens.fieldGap

            Txt {
                width: fold.width
                visible: fold.note !== ""
                role: "caption"
                wrapMode: Text.Wrap
                text: fold.note
            }
            ScrollList {
                id: lines
                width: fold.width
                height: Math.min(contentHeight, Tokens.storeSheetScroll)
                spacing: Tokens.controlGap
                model: fold.model
                delegate: fold.delegate
            }
        }
    }
}
