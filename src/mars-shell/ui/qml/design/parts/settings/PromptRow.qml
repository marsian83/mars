pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property var lines
    property int columns: 0
    property bool chosen: false
    property bool applying: false
    property string cursorShape: "block"
    property bool suggestions: true
    property bool colours: true

    clickable: true
    spokenRole: Accessible.RadioButton
    spokenChosen: chosen
    busy: waiting.shown
    below: Component {
        CardFace {
            chosen: row.chosen
            radius: Tokens.small
            color: Theme.role("terminal_bg")
            implicitHeight: picture.implicitHeight
            TerminalPicture {
                id: picture
                width: parent.width
                lines: row.lines
                columns: row.columns
                codeFont: Tokens.fontMono
                emojiFont: Tokens.fontEmoji
                inset: Tokens.promptInset
                pixelSize: Tokens.promptRowPixels
                cursorShape: row.cursorShape
                suggestions: row.suggestions
                colours: row.colours
            }
        }
    }

    Pending { id: waiting; active: row.applying }
}
