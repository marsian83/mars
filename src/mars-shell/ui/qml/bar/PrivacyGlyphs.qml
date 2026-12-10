pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: glyphs

    required property bool camera
    required property bool microphone
    required property bool screen

    component Part: Reveal {
        id: part
        required property string glyph
        required property color ink
        keepRoom: false
        Glyph {
            text: part.glyph
            color: part.ink
            font.pixelSize: Tokens.barText
        }
    }

    spacing: Tokens.controlGap * Math.min(1, ...[cameraPart, microphonePart, screenPart].filter(shown => shown.visible).map(shown => shown.share))

    Part {
        id: cameraPart
        open: glyphs.camera
        glyph: Tokens.glyphCamera
        ink: Tokens.inUseCamera
    }
    Part {
        id: microphonePart
        open: glyphs.microphone
        glyph: Tokens.glyphMic
        ink: Tokens.inUseMicrophone
    }
    Part {
        id: screenPart
        open: glyphs.screen
        glyph: Tokens.glyphShareScreen
        ink: Tokens.inUseScreen
    }
}
