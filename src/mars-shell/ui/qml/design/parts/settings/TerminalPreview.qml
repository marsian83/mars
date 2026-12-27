pragma ComponentBehavior: Bound
import QtQuick

CardFace {
    id: preview

    property var lines: []
    property int columns: 0
    property string textSize: "default"
    property string cursorShape: "block"
    property bool blinking: false
    property bool suggestions: true
    property bool colours: true
    property bool cursorLit: true
    readonly property var drawnAt: Tokens.terminalPreviewText[textSize] ?? Tokens.terminalPreviewText.default

    implicitHeight: Tokens.terminalPreviewHeight
    radius: Tokens.card
    color: Theme.role("terminal_bg")

    Item {
        anchors.fill: parent
        clip: true
        TerminalPicture {
            y: parent.height - height
            width: parent.width
            height: implicitHeight
            lines: preview.lines.slice(-preview.drawnAt.rows)
            rows: preview.drawnAt.rows
            columns: preview.columns
            codeFont: Tokens.fontMono
            emojiFont: Tokens.fontEmoji
            inset: Tokens.cardPad
            pixelSize: preview.drawnAt.pixels
            cursorShape: preview.cursorShape
            cursorLit: preview.cursorLit
            suggestions: preview.suggestions
            colours: preview.colours
        }
    }

    Timer {
        running: preview.blinking && preview.OnScreen.decorates
        repeat: true
        interval: Tokens.terminalBlinkMs
        onRunningChanged: preview.cursorLit = true
        onTriggered: preview.cursorLit = !preview.cursorLit
    }
}
