pragma ComponentBehavior: Bound
import QtQuick

InsetCard {
    id: card

    required property var message
    required property ChatView chatView
    property bool wide: false

    readonly property MessageMedia media: MessageMedia { message: card.message }
    readonly property string url: message.href ?? ""
    readonly property real across: chatView.room.pictureWidth
    readonly property real sentWidth: message.width ?? 0
    readonly property real sentHeight: message.height ?? 0

    mine: !!message.me
    pad: wide ? 0 : padAround
    clickable: url !== ""
    tip: url
    onClicked: chatView.openLink(message, url)
    implicitWidth: wide ? across : Math.min(chatView.room.wordsWidth, row.implicitWidth + 2 * pad)
    implicitHeight: (wide ? picture.height + words.implicitHeight + 2 * wordsPadY : row.implicitHeight + 2 * pad)

    RoundImage {
        id: picture
        visible: card.wide
        width: card.across
        height: card.wide && card.sentWidth > 0 ? Math.round(card.across * Math.min(card.sentHeight / card.sentWidth, card.wideMostShare)) : 0
        source: card.wide ? Shell.fileUrl(card.media.file) : ""
    }
    Row {
        id: row
        y: card.wide ? picture.height + card.wordsPadY : 0
        x: card.wide ? card.wordsPadX : 0
        width: card.width - 2 * card.pad - (card.wide ? 2 * card.wordsPadX : 0)
        spacing: Tokens.pad
        RoundImage {
            id: thumb
            visible: !card.wide && card.media.still !== ""
            width: visible ? card.chatView.room.zoomed(Tokens.messageLinkThumb) : 0
            height: width
            source: visible ? Shell.fileUrl(card.media.still) : ""
        }
        CardWords {
            id: words
            width: row.width - (thumb.visible ? thumb.width + row.spacing : 0)
            title: card.message.title ?? ""
            description: card.message.description ?? ""
            site: card.message.site ?? ""
        }
    }
}
