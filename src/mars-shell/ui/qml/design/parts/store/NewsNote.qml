pragma ComponentBehavior: Bound
import QtQuick

InsetCard {
    id: note

    required property var news
    required property bool handled
    signal opened()
    signal dismissed()

    readonly property bool blocking: news.blocking === true

    Column {
        width: parent.width
        spacing: Tokens.controlGap

        Item {
            width: parent.width
            height: Math.max(heading.implicitHeight, close.visible ? close.implicitHeight : 0)
            Txt {
                id: heading
                width: parent.width - (close.visible ? close.width + Tokens.controlGap : 0)
                anchors.verticalCenter: parent.verticalCenter
                role: "strong"
                wrapMode: Text.Wrap
                text: note.news.title ?? ""
            }
            GlyphButton {
                id: close
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                visible: !note.blocking
                glyph: Tokens.glyphClose
                tip: "Dismiss"
                onClicked: note.dismissed()
            }
        }
        Txt {
            width: parent.width
            visible: note.blocking
            role: note.handled ? "sub" : "accent"
            wrapMode: Text.Wrap
            text: note.handled ? "Opened. Follow its steps if they apply to you."
                               : "Arch Linux asks you to read this before updating."
        }
        Button {
            kind: "link"
            text: "Read the news"
            tip: note.news.link ?? ""
            onClicked: {
                Launch.call("spawn.open", { uri: note.news.link }, Core.logged("store: open Arch news"))
                note.opened()
            }
        }
    }
}
