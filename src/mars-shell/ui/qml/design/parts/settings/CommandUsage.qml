pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: example

    required property var usage
    required property bool canType
    signal typeAsked()

    readonly property bool first: Positioner.isFirstItem

    function shownCode(): string {
        return usage.pieces.map(piece => {
            const text = Format.escaped(piece.text).replace(/\n/g, "<br>")
            return piece.blank ? `<font color="${Theme.accent}">${text}</font>` : text
        }).join("")
    }

    implicitHeight: Math.max(words.implicitHeight, buttons.implicitHeight) + 2 * Tokens.gap

    Rectangle {
        visible: !example.first
        x: Tokens.pad
        width: example.width - 2 * Tokens.pad
        height: 1
        color: Theme.alpha(Theme.fg, Tokens.divider)
    }
    Column {
        id: words
        x: Tokens.pad
        width: buttons.x - x - Tokens.gap
        anchors.verticalCenter: parent.verticalCenter
        spacing: Tokens.usageLineGap
        Txt {
            width: parent.width
            mono: true
            wrapMode: Text.Wrap
            textFormat: Text.StyledText
            Accessible.name: example.usage.usage
            text: example.shownCode()
        }
        Txt {
            width: parent.width
            role: "sub"
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            visible: text !== ""
            text: example.usage.description
        }
    }
    Row {
        id: buttons
        anchors.right: parent.right
        anchors.rightMargin: Tokens.pad
        anchors.verticalCenter: parent.verticalCenter
        spacing: Tokens.iconGap
        CopyButton {
            objectName: example.objectName + ".copy"
            text: example.usage.usage
            Accessible.name: `${tip} ${example.usage.usage}`
        }
        GlyphButton {
            objectName: example.objectName + ".type"
            visible: example.canType
            glyph: Tokens.glyphTerminal
            tip: "Type in a terminal"
            Accessible.name: `Type ${example.usage.usage} in a terminal`
            onClicked: example.typeAsked()
        }
    }
}
