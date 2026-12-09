pragma ComponentBehavior: Bound
import QtQuick

SketchLine {
    id: field

    required property real inset
    required property real gap
    required property real mark
    required property int typed

    color: Theme.alpha(Theme.fg, Tokens.fill)

    Row {
        x: field.inset
        anchors.verticalCenter: parent.verticalCenter
        spacing: field.gap
        Glyph {
            anchors.verticalCenter: parent.verticalCenter
            text: Tokens.glyphSearch
            font.pixelSize: Tokens.caption
            color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
        }
        Repeater {
            model: field.typed
            SketchLine {
                y: (field.mark - thick) / 2
                length: field.mark / 2
                color: Theme.fg
            }
        }
        Rectangle {
            anchors.verticalCenter: parent.verticalCenter
            width: 1
            height: field.mark
            color: Theme.accent
        }
    }
}
