pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property var lines
    property int columns: 0
    property bool chosen: false
    property bool applying: false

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
            }
        }
    }

    Pending { id: waiting; active: row.applying }
}
