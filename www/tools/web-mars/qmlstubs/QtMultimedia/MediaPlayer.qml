import QtQuick

QtObject {
    enum PlaybackState { StoppedState, PlayingState, PausedState }
    enum MediaStatus { NoMedia, LoadingMedia, LoadedMedia, StalledMedia, BufferingMedia, BufferedMedia, EndOfMedia, InvalidMedia }
    enum Error { NoError, ResourceError, FormatError, NetworkError, AccessDeniedError }

    property url source
    property var videoOutput: null
    property var audioOutput: null
    property int playbackState: MediaPlayer.StoppedState
    property int mediaStatus: MediaPlayer.NoMedia
    property real position: 0
    property real duration: 0
    property real playbackRate: 1
    property int loops: 1
    readonly property bool playing: playbackState === MediaPlayer.PlayingState
    readonly property bool hasVideo: false
    readonly property bool hasAudio: false
    readonly property string errorString: "Media playback is not available in the browser preview"

    signal errorOccurred(int error, string errorString)

    function play(): void {}
    function pause(): void {}
    function stop(): void {
        playbackState = MediaPlayer.StoppedState
    }
    function setPosition(at: real): void {
        position = at
    }
}
