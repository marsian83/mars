pragma ComponentBehavior: Bound
import QtQuick

Grow {
    id: entry

    required property bool touching
    required property bool asking
    required property bool echo
    required property string placeholder
    readonly property alias text: field.text

    signal accepted()
    signal keyPressed(var event)

    function take(typed: string): void {
        clear()
        if (typed !== "")
            field.setText(typed)
        Qt.callLater(entry.focusTyping)
    }
    function focusTyping(): void {
        if (asking)
            field.focusField()
    }
    function clear(): void { field.setText("") }
    function forget(): void {
        clear()
        field.revealed = false
    }
    function refuse(): void { mark.refuse() }

    Item {
        width: entry.width
        height: entry.touching ? Tokens.sheetMark : field.height

        FingerprintMark {
            id: mark
            x: (entry.width - size) / 2
            y: (entry.height - size) / 2
            size: Tokens.sheetMark
            shown: entry.touching
        }
        Fade {
            current: !entry.touching
            width: entry.width
            height: field.height
            y: (entry.height - height) / 2
            Field {
                id: field
                objectName: "polkit.field"
                width: entry.width
                password: !entry.echo
                placeholder: entry.placeholder
                enabled: entry.asking
                onAccepted: entry.accepted()
                onKeyPressed: event => entry.keyPressed(event)
            }
        }
    }
}
