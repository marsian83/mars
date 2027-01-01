pragma ComponentBehavior: Bound
import QtQuick

InsetCard {
    id: card

    required property var message
    required property ChatView chatView

    readonly property int pageSize: chatView.room.zoomed(Tokens.documentPage)
    readonly property bool paged: (message.thumb ?? "") !== ""
    readonly property real progress: message.progress ?? -1

    mine: !!message.me
    clickable: true
    tip: (message.media ?? "") !== "" ? "Open it"
       : progress >= 0 ? "Open it once it's downloaded"
       : "Fetch and open it"
    onClicked: chatView.fetch(message)
    implicitWidth: Math.min(chatView.room.wordsWidth, Math.max(chatView.room.zoomed(Tokens.documentWidth), row.implicitWidth + 2 * pad))
    implicitHeight: row.implicitHeight + 2 * pad

    Row {
        id: row
        width: parent.width
        spacing: Tokens.pad
        Image {
            id: page
            visible: card.paged
            anchors.verticalCenter: parent.verticalCenter
            width: visible ? card.pageSize : 0
            height: visible ? Math.min(card.chatView.room.zoomed(Tokens.documentPageMax), Math.round(width * implicitHeight / Math.max(1, implicitWidth))) : 0
            source: card.paged ? Shell.fileUrl(card.message.thumb) : ""
            fillMode: Image.PreserveAspectCrop
        }
        Item {
            id: glyphSlot
            visible: !card.paged
            anchors.verticalCenter: parent.verticalCenter
            width: card.pageSize
            height: card.pageSize
            Glyph {
                anchors.centerIn: parent
                visible: !fetchMark.stoppable
                text: card.chatView.documentGlyph(card.message.doc_kind ?? "")
                font.pixelSize: card.chatView.room.zoomed(Tokens.messageDocGlyph)
                color: Theme.alpha(Theme.fg, Tokens.glyphAlpha)
            }
        }
        CardWords {
            anchors.verticalCenter: parent.verticalCenter
            width: row.width - x
            title: card.message.title || "Document"
            description: [card.message.doc_line ?? "", card.message.doc_size ? Format.bytes(card.message.doc_size) : ""].filter(part => part !== "").join(" · ")
        }
    }
    MessageLift { message: card.message; chatView: card.chatView }
    MediaMark {
        id: fetchMark
        readonly property Item lead: card.paged ? page : glyphSlot
        visible: fetchMark.stoppable
        width: card.pageSize
        height: width
        x: fetchMark.lead.x + (fetchMark.lead.width - fetchMark.width) / 2
        anchors.verticalCenter: row.verticalCenter
        progress: card.progress
        onStopAsked: card.chatView.stopFetch(card.message)
    }
}
