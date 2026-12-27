pragma ComponentBehavior: Bound
import QtQuick

Appear {
    id: note

    required property string kind
    property bool active: true

    readonly property real noteWidth: 96
    readonly property real pillWidth: 60
    readonly property real noteHeight: 24
    readonly property real corner: 7
    readonly property real inset: 6
    readonly property real gap: 2
    readonly property real mark: 12
    readonly property real dotSize: 4
    readonly property int dots: 4
    readonly property real listenFrom: 0.5
    readonly property list<real> lines: [46, 30]
    readonly property bool listening: lastKind === "listening"
    readonly property var glyphs: ({ updated: Tokens.glyphUpdated, learned: Tokens.glyphCheck, copied: Tokens.glyphCopy, listening: Tokens.glyphMic })
    property string lastKind

    shown: active && kind !== ""
    origin: Qt.point(0, 0.5)
    onKindChanged: if (kind !== "") lastKind = kind

    SketchSurface {
        implicitWidth: note.listening ? note.pillWidth : note.noteWidth
        implicitHeight: note.noteHeight
        radius: note.listening ? height / 2 : note.corner

        Row {
            x: note.inset
            anchors.verticalCenter: parent.verticalCenter
            spacing: note.inset
            SketchLine {
                anchors.verticalCenter: parent.verticalCenter
                length: note.mark
                thick: note.mark
                radius: note.lastKind === "message" || note.lastKind === "swatch" ? note.mark / 2 : note.gap
                color: note.lastKind === "swatch" ? Theme.purple
                     : note.lastKind === "picture" ? Theme.alpha(Theme.accent, Tokens.secondaryAlpha)
                     : Theme.alpha(Theme.accent, Tokens.selected)
                Glyph {
                    anchors.centerIn: parent
                    text: note.glyphs[note.lastKind] ?? ""
                    font.pixelSize: Tokens.caption
                    color: Theme.accent
                }
            }
            Column {
                visible: !note.listening
                anchors.verticalCenter: parent.verticalCenter
                spacing: note.gap
                Repeater {
                    model: note.lines
                    SketchLine {
                        required property real modelData
                        required property int index
                        length: modelData
                        color: index === 0 ? Theme.alpha(Theme.fg, Tokens.secondaryAlpha) : Theme.alpha(Theme.fg, Tokens.selected)
                    }
                }
            }
            Row {
                visible: note.listening
                anchors.verticalCenter: parent.verticalCenter
                spacing: note.gap + 1
                Repeater {
                    model: note.dots
                    SketchLine {
                        id: voiceDot
                        required property int index
                        anchors.verticalCenter: parent.verticalCenter
                        length: note.dotSize
                        thick: note.dotSize
                        color: Theme.accent
                        SequentialAnimation on scale {
                            running: note.visible && note.listening && !Tokens.reducedMotion
                            loops: Animation.Infinite
                            PauseAnimation { duration: voiceDot.index * Tokens.stateMs }
                            ScaleAnimator { target: voiceDot; from: 1; to: note.listenFrom; duration: Tokens.revealMs }
                            ScaleAnimator { target: voiceDot; from: note.listenFrom; to: 1; duration: Tokens.revealMs }
                        }
                    }
                }
            }
        }
    }
}
