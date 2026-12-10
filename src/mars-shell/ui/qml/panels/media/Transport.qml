pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: transport

    required property var can
    required property bool playing
    required property bool reachable
    required property bool hasLyrics
    required property bool lyricsShown
    required property string lyricsTip
    signal acted(string cmd)
    signal lyricsToggled()

    readonly property string playGlyph: playing ? Tokens.glyphPause : Tokens.glyphPlay

    implicitHeight: Math.max(buttons.implicitHeight, toggle.implicitHeight)

    function skip(direction: int): void {
        (direction < 0 ? previous : next).dart(direction)
        acted(direction < 0 ? "previous" : "next")
    }
    function settle(): void {
        for (const b of [previous, play, next, toggle])
            b.settleGlyph()
    }

    onPlayGlyphChanged: play.pop()

    Row {
        id: buttons
        anchors.centerIn: parent
        spacing: Tokens.mediaTransportGap

        GlyphButton {
            id: previous
            objectName: "media.previous"
            activeFocusOnTab: false
            anchors.verticalCenter: parent.verticalCenter
            width: Tokens.mediaControl
            height: Tokens.mediaControl
            glyph: Tokens.glyphTrackPrevious
            glyphSize: Tokens.mediaControlGlyph
            enabled: transport.reachable && transport.can.previous === true
            onClicked: transport.skip(-1)
        }
        GlyphButton {
            id: play
            objectName: "media.play"
            activeFocusOnTab: false
            anchors.verticalCenter: parent.verticalCenter
            width: Tokens.mediaPlay
            height: Tokens.mediaPlay
            glyph: transport.playGlyph
            glyphSize: Tokens.mediaPlayGlyph
            enabled: transport.reachable && (transport.can.play === true || transport.can.pause === true)
            onClicked: transport.acted("play-pause")
        }
        GlyphButton {
            id: next
            objectName: "media.next"
            activeFocusOnTab: false
            anchors.verticalCenter: parent.verticalCenter
            width: Tokens.mediaControl
            height: Tokens.mediaControl
            glyph: Tokens.glyphTrackNext
            glyphSize: Tokens.mediaControlGlyph
            enabled: transport.reachable && transport.can.next === true
            onClicked: transport.skip(1)
        }
    }

    GlyphButton {
        id: toggle
        objectName: "media.lyrics"
        activeFocusOnTab: false
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        width: Tokens.mediaToggleWidth
        height: Tokens.mediaToggleHeight
        glyph: Tokens.glyphLyrics
        glyphSize: Tokens.mediaToggleGlyph
        glyphAlpha: Tokens.mediaToggleGlyphAlpha
        enabled: transport.hasLyrics
        on: transport.lyricsShown
        tip: transport.lyricsTip
        onClicked: transport.lyricsToggled()
    }
}
