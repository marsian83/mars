pragma ComponentBehavior: Bound
import QtQuick

Reveal {
    id: reveal

    required property Topic record
    readonly property real inset: 9
    readonly property real gap: 5
    readonly property real hoverShade: 1.1

    open: record.data.on ?? false
    keepRoom: true

    RoundedBox {
        id: recPill
        width: recRow.implicitWidth + 2 * reveal.inset
        height: Tokens.barModuleHeight
        radius: height / 2
        color: recMouse.containsMouse ? Theme.shade(Theme.red, reveal.hoverShade) : Theme.red
        Row {
            id: recRow
            x: reveal.inset
            height: parent.height
            spacing: reveal.gap
            Glyph {
                height: parent.height
                text: Tokens.glyphRecord
                color: Theme.bg
                font.pixelSize: Tokens.barText
                font.weight: Font.Bold
                opacity: (reveal.record.data.beat ?? false) ? Tokens.tertiaryAlpha : 1
                Behavior on opacity { NumberAnimation { duration: Tokens.beatMs } }
            }
            Txt {
                height: parent.height
                text: Format.clock(reveal.record.data.seconds ?? 0)
                color: Theme.bg
                num: true
                font.family: Tokens.fontMono
                size: Tokens.barText
                font.weight: Font.Bold
            }
        }
        MouseArea {
            id: recMouse
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.AllButtons
            onReleased: if (containsMouse) Core.call("capture.record")
        }
        TipHover { text: "Recording · click to stop"; muted: recMouse.pressed }
    }
}
