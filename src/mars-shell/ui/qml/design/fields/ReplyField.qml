pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: reply

    property alias text: field.text
    property alias input: field.input
    property string placeholder
    property bool sending: false
    readonly property bool sendable: !sending && text.trim() !== ""
    signal sent(string text)
    signal cancelled()

    function focusField(): void { field.focusField() }
    function send(): void {
        if (sendable)
            sent(text)
    }

    spacing: Tokens.controlGap

    MultilineField {
        id: field
        width: reply.width - reply.spacing - Tokens.composeButton
        lines: Tokens.composeLines
        placeholder: reply.placeholder
        onKeyPressed: event => {
            if (event.key === Qt.Key_Escape) {
                if (!reply.sending)
                    reply.cancelled()
                event.accepted = true
            } else if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && !(event.modifiers & Qt.ShiftModifier)) {
                reply.send()
                event.accepted = true
            }
        }
        Binding { target: field.input; property: "readOnly"; value: reply.sending }
    }
    Button {
        anchors.bottom: parent.bottom
        width: Tokens.composeButton
        height: Tokens.composeButton
        enabled: reply.sendable || waiting.shown
        kind: "icon"
        glyph: Tokens.glyphSend
        swap: GlyphSwap { busy: waiting.shown }
        glyphSize: Tokens.composeGlyph
        activeFocusOnTab: false
        onClicked: reply.send()
        tip: "Send (Enter)"

        Pending { id: waiting; active: reply.sending }
    }
}
