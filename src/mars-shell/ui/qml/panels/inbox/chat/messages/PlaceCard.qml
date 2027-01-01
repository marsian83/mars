pragma ComponentBehavior: Bound
import QtQuick

InsetCard {
    id: card

    required property var message
    required property ChatView chatView

    readonly property real across: chatView.room.pictureWidth
    readonly property bool thumbed: (message.thumb ?? "") !== ""

    mine: !!message.me
    pad: 0
    clickable: (message.url ?? "") !== ""
    tip: clickable ? "Open the map" : ""
    onClicked: chatView.openLink(message, message.url)
    implicitWidth: across
    implicitHeight: picture.height + row.implicitHeight + 2 * wordsPadY

    Item {
        id: picture
        width: card.across
        height: Math.round(card.across * card.placeShare)
        RoundImage {
            anchors.fill: parent
            visible: card.thumbed
            source: card.thumbed ? Shell.fileUrl(card.message.thumb) : ""
        }
        MapTiles {
            anchors.fill: parent
            visible: !card.thumbed
            tiles: card.message.map_tiles ?? []
        }
    }
    Row {
        id: row
        x: card.wordsPadX
        y: picture.height + card.wordsPadY
        width: card.width - 2 * card.wordsPadX
        spacing: Tokens.controlGap
        Glyph {
            text: card.chatView.kindGlyph("location")
            font.pixelSize: card.chatView.room.zoomed(Tokens.title)
            color: Theme.alpha(Theme.fg, Tokens.glyphAlpha)
        }
        CardWords {
            width: row.width - x
            title: card.message.title || "Location"
            description: card.message.description || card.message.place_line || ""
            numbers: !card.message.description
        }
    }
}
