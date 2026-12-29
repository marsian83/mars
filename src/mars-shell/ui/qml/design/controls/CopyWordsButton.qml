pragma ComponentBehavior: Bound
import QtQuick

Button {
    id: button

    property string words
    property bool copied: false
    property bool refused: false
    signal failed(why: string)

    text: copied ? "Copied" : refused ? "Couldn’t copy" : "Copy"
    glyph: copied ? Tokens.glyphCheck : Tokens.glyphCopy
    swap: GlyphSwap { among: [Tokens.glyphCopy, Tokens.glyphCheck] }
    glyphSize: Tokens.secondary
    enabled: words !== ""
    onClicked: Core.call("clipboard.copy", { text: words }, (ok, reply) => {
        button.copied = ok
        button.refused = !ok
        reset.restart()
        if (!ok)
            button.failed(Format.failure(reply))
    })

    Timer {
        id: reset
        interval: Tokens.copiedMs
        onTriggered: button.copied = button.refused = false
    }
}
