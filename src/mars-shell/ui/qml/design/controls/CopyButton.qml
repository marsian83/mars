pragma ComponentBehavior: Bound
import QtQuick

GlyphButton {
    id: button

    property bool copied: false
    property string text: ""
    property bool sensitive: false
    signal copy()

    tip: copied ? "Copied" : "Copy"
    onClicked: {
        if (text !== "")
            Core.call("clipboard.copy", { text: text, sensitive: sensitive }, Core.logged("clipboard.copy"))
        copy()
        copied = true
        reset.restart()
    }

    component Face: BlurFade {
        id: face
        required property string mark
        anchors.fill: parent
        anchors.margins: -face.sigma
        Glyph {
            anchors.centerIn: parent
            text: face.mark
            font.pixelSize: button.glyphSize
            color: button.glyphColor
        }
    }

    Face { mark: Tokens.glyphCopy; current: !button.copied }
    Face { mark: Tokens.glyphCheck; current: button.copied }

    Timer {
        id: reset
        interval: Tokens.copiedMs
        onTriggered: button.copied = false
    }
}
