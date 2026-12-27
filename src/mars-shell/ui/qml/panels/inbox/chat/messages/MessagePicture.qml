pragma ComponentBehavior: Bound
import QtQuick

MediaShot {
    id: picture

    required property var message
    required property ChatView chatView

    readonly property MessageMedia media: MessageMedia { message: picture.message }
    readonly property string kind: media.kind
    readonly property bool gif: !!message.gif
    readonly property string videoBadge: [message.video_seconds ? Format.clock(message.video_seconds) : "",
                                          message.video_size ? Format.bytes(message.video_size) : ""].filter(part => part !== "").join(" · ")
    readonly property bool moves: gif || !!message.animated || animatedFile

    source: media.file
    animatedFile: media.animatedFile
    thumb: media.thumb
    loopFile: gif ? message.media ?? "" : ""
    sticker: media.sticker
    playMark: media.film && !gif
    moving: moves && chatView.moving && chatView.halfInSight(picture, chatView.sight)
    badge: gif ? (plays ? "" : "GIF") : media.film ? videoBadge : ""
    progress: message.progress ?? -1
    clickable: !media.sticker
    onClicked: chatView.view(message.id)
    onStopAsked: chatView.stopFetch(message)

    MessageLift { message: picture.message; chatView: picture.chatView }
    SecondaryTap { onAsked: (x, y) => picture.chatView.messageMenu.openAt(picture.message, null, picture, x, y, "") }
}
