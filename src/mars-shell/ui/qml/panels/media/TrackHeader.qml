pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: header

    required property var now
    required property string cover
    required property bool playing
    required property bool moving
    readonly property string subtitle: now.subtitle ?? ""
    readonly property string tooltip: now.tooltip ?? ""

    spacing: Tokens.mediaArtGap

    function settle(): void {
        art.setScale(playing ? 1 : Tokens.mediaArtPaused, false, Feels.glide)
        lifted.jump(lifted.target)
    }

    onPlayingChanged: art.setScale(playing ? 1 : Tokens.mediaArtPaused, true, Feels.glide)
    Component.onCompleted: settle()

    Spring { id: lifted; essential: true; feel: Feels.glide; target: header.playing ? 1 : 0 }

    Nudge {
        id: art
        width: Tokens.mediaArt
        height: Tokens.mediaArt
        anchors.verticalCenter: parent.verticalCenter

        Item {
            id: artBox
            width: Tokens.mediaArt
            height: Tokens.mediaArt

            Shadow {
                card: artBox
                radius: picture.radius
                room: Tokens.shadowArtRoom
                layers: {
                    const low = Tokens.shadowArtLow[0], high = Tokens.shadowArt[0], l = lifted.value
                    return [[low[0] + (high[0] - low[0]) * l, low[1] + (high[1] - low[1]) * l, low[2] + (high[2] - low[2]) * l], [0, 0, 0]]
                }
            }
            RoundedBox {
                anchors.fill: parent
                Concentric.minimum: Tokens.small
                color: Theme.alpha(Theme.fg, Tokens.fill)
            }
            Glyph {
                anchors.centerIn: parent
                visible: picture.status !== Image.Ready
                text: Tokens.glyphMusic
                font.pixelSize: Tokens.glyphVacant
                color: Theme.alpha(Theme.fg, Tokens.quietAlpha)
            }
            RoundImage {
                id: picture
                anchors.fill: parent
                Concentric.minimum: Tokens.small
                radius: Concentric.largest
                source: header.cover
            }
        }
    }

    Column {
        id: names
        anchors.verticalCenter: parent.verticalCenter
        width: header.width - Tokens.mediaArt - header.spacing - Tokens.mediaTitleEnd

        Marquee {
            maxWidth: names.width
            text: header.now.title ?? ""
            running: header.moving
            hovered: titleHover.hovered
            font.pixelSize: Tokens.title
            font.weight: Font.DemiBold
            TipHover { id: titleHover; text: header.tooltip }
        }
        Marquee {
            visible: header.subtitle !== ""
            maxWidth: names.width
            text: header.subtitle
            running: header.moving
            hovered: subtitleHover.hovered
            font.pixelSize: Tokens.secondary
            color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
            HoverHandler { id: subtitleHover }
        }
    }
}
