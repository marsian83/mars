pragma ComponentBehavior: Bound
import QtQuick
import QtMultimedia

Item {
    id: stage
    required property var post
    required property string service
    required property color subInk
    property bool paused: false
    property string file: ""
    property bool broken: false
    readonly property string kind: post.kind ?? "text"
    readonly property string text: post.text ?? ""
    readonly property bool plays: ["video", "voice", "audio"].indexOf(kind) >= 0
    readonly property bool films: plays && !broken
    readonly property bool fetching: films && file === ""
    readonly property real share: player.duration > 0 ? player.position / player.duration : 0
    readonly property MessageMedia media: MessageMedia { message: stage.post }
    readonly property string still: media.still
    signal ended()
    signal failed()

    function begin(): void {
        player.stop()
        file = ""
        broken = false
        if (!plays)
            return
        if (post.media) {
            file = post.media
            return
        }
        const asked = post.id
        Core.call("inbox.fetch", { service: service, chat: "status@broadcast", message: asked, open: false }, (ok, answer) => {
            if (stage.post.id !== asked)
                return
            if (ok && answer.path)
                stage.file = answer.path
            else
                stage.fail()
        })
    }
    function end(): void {
        player.stop()
        file = ""
    }
    function fail(): void {
        if (broken)
            return
        broken = true
        failed()
    }

    onPausedChanged: if (file !== "") paused ? player.pause() : player.play()

    TextCard {
        visible: stage.kind === "text"
        anchors.centerIn: parent
        height: parent.height
        width: Math.min(parent.width, height * upright)
        text: stage.text
        ground: (stage.post.background ?? "") !== "" ? stage.post.background : defaultGround
    }
    RoundImage {
        visible: stage.kind === "image" || stage.kind === "video"
        anchors.fill: parent
        fillMode: Image.PreserveAspectFit
        source: stage.still !== "" ? "file://" + stage.still : ""
    }
    VideoOutput {
        id: output
        anchors.fill: parent
        visible: stage.kind === "video" && player.hasVideo
        fillMode: VideoOutput.PreserveAspectFit
    }
    Column {
        visible: stage.kind === "voice" || stage.kind === "audio"
        anchors.centerIn: parent
        spacing: Tokens.pad
        Glyph { anchors.horizontalCenter: parent.horizontalCenter; text: Tokens.glyphMic; font.pixelSize: Tokens.statusVoiceGlyph; color: stage.subInk }
        Txt { anchors.horizontalCenter: parent.horizontalCenter; role: "sub"; color: stage.subInk; text: "Voice note" }
    }
    Txt {
        visible: stage.fetching && stage.kind === "video"
        anchors.centerIn: parent
        role: "sub"
        color: stage.subInk
        text: "Fetching…"
    }
    Txt {
        visible: ["text", "image", "video", "voice", "audio"].indexOf(stage.kind) < 0
        anchors.centerIn: parent
        role: "sub"
        color: stage.subInk
        text: "Open it on your phone"
    }
    MediaPlayer {
        id: player
        source: stage.file !== "" ? "file://" + stage.file : ""
        videoOutput: output
        audioOutput: AudioOutput {}
        onSourceChanged: if (source.toString() !== "" && !stage.paused) play()
        onMediaStatusChanged: if (mediaStatus === MediaPlayer.EndOfMedia) stage.ended()
        onErrorOccurred: stage.fail()
    }
}
