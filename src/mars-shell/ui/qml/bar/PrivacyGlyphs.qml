pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: glyphs

    required property bool camera
    required property bool screen

    spacing: Tokens.controlGap * Math.min(cameraPart.share, screenPart.share)

    Reveal {
        id: cameraPart
        open: glyphs.camera
        keepRoom: false
        Glyph {
            text: Tokens.glyphCamera
            color: Tokens.inUseCamera
            font.pixelSize: Tokens.barText
        }
    }
    Reveal {
        id: screenPart
        open: glyphs.screen
        keepRoom: false
        Glyph {
            text: Tokens.glyphShareScreen
            color: Tokens.inUseScreen
            font.pixelSize: Tokens.barText
        }
    }
}
