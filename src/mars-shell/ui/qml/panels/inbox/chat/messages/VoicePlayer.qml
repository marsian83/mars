pragma ComponentBehavior: Bound
import QtQuick
import QtMultimedia

Item {
    id: voice

    required property ChatView chatView
    property string messageId
    readonly property bool playing: player.playbackState === MediaPlayer.PlayingState
    readonly property real duration: player.duration
    readonly property real share: duration > 0 ? player.position / duration : 0
    readonly property string remaining: Format.clock((playing || player.position > 0 ? duration - player.position : duration) / 1000)

    function toggle(message: var): void {
        if (messageId === message.id) {
            playing ? player.pause() : player.play()
            return
        }
        stop()
        if (!message.media) {
            chatView.act("fetch", { message: message.id }, null, null)
            return
        }
        messageId = message.id
        player.source = Shell.fileUrl(message.media)
        player.play()
        if (message.kind === "voice" && !message.me)
            chatView.act("played", { message: message.id }, null, null)
    }
    function stop(): void {
        player.stop()
        player.source = ""
        messageId = ""
    }

    MediaPlayer {
        id: player
        audioOutput: AudioOutput {}
        onMediaStatusChanged: if (mediaStatus === MediaPlayer.EndOfMedia) voice.stop()
        onErrorOccurred: voice.stop()
    }
}
