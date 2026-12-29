pragma ComponentBehavior: Bound
import QtQuick

GlyphButton {
    id: button

    property bool copied: false
    property string text: ""
    property bool sensitive: false
    signal copy()

    glyph: copied ? Tokens.glyphCheck : Tokens.glyphCopy
    swap: GlyphSwap { among: [Tokens.glyphCopy, Tokens.glyphCheck] }
    tip: copied ? "Copied" : "Copy"
    onClicked: {
        if (text !== "")
            Core.call("clipboard.copy", { text: text, sensitive: sensitive }, Core.logged("clipboard.copy"))
        copy()
        copied = true
        reset.restart()
    }

    Timer {
        id: reset
        interval: Tokens.copiedMs
        onTriggered: button.copied = false
    }
}
